use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};
use sofadec_core::ConfigStore;
use sofadec_engine::EngineEvent;
use sofadec_platform::{ActiveWindowTracker, InputInjector, InputSource, KeyState, OutKey};
use sofadec_platform_linux::{
    EvdevSource, KeycodeTable, UinputSink, X11WindowTracker, find_remote_nodes,
};

mod asr_cmd;

#[derive(Parser)]
#[command(
    name = "sofadec",
    version,
    about = "SofaDeck CLI: Linux remote control deck"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List matched remote control input nodes
    Scan,
    /// Capture and print decoded logical buttons
    Listen,
    /// Capture and print raw evdev key codes for building the mapping table
    Learn,
    /// Run the full headless deck engine (mapping + gestures + injection + app profiles)
    Run,
    /// Print active X11 window changes
    Watch,
    /// Verify uinput injection by sending a harmless combo (Ctrl+Shift) and a 10px mouse nudge
    InjectTest,
    /// Print and initialize config files
    ConfigPath,
    /// Export full config bundle (bindings, profiles, keycodes, settings) to a YAML file
    Export { path: PathBuf },
    /// Import full config bundle from YAML (backs up current config first)
    Import { path: PathBuf },
    /// Export a single app profile by id to a YAML file
    ExportProfile { id: String, path: PathBuf },
    /// Import a single app profile from YAML (upserts by id, backs up current config first)
    ImportProfile { path: PathBuf },
    /// Download and verify the local SenseVoice int8 ASR model (~228 MiB)
    ModelDownload {
        /// Custom model directory (defaults to ~/.local/share/sofadec/models/sense-voice-int8)
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Transcribe a WAV file offline with SenseVoice (never injects keystrokes)
    AsrTest {
        /// Path to a mono/stereo 16-bit PCM WAV file
        wav: PathBuf,
        /// Custom model directory (defaults to settings.yaml / app data dir)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Recognition language hint (zh, en, ja, ko, yue, auto; defaults to settings.yaml)
        #[arg(long)]
        language: Option<String>,
        /// Extra correction rule "from => to" (repeatable; merged with settings.yaml rules)
        #[arg(long, value_name = "FROM => TO")]
        correction: Vec<String>,
    },
}

fn ctrlc_flag() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let f2 = flag.clone();
    ctrlc::set_handler(move || f2.store(true, Ordering::Relaxed)).ok();
    flag
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .with_target(false)
        .init();

    let cli = Cli::parse();
    match cli.command {
        Command::Scan => cmd_scan(),
        Command::Listen => cmd_capture(false),
        Command::Learn => cmd_capture(true),
        Command::Run => cmd_run(),
        Command::Watch => cmd_watch(),
        Command::InjectTest => cmd_inject_test(),
        Command::ConfigPath => cmd_config_path(),
        Command::Export { path } => {
            let store = ConfigStore::user_default()?;
            store.export_bundle(&path)?;
            println!("Exported config bundle to {}", path.display());
            Ok(())
        }
        Command::Import { path } => {
            let store = ConfigStore::user_default()?;
            let outcome = store.import_bundle(&path)?;
            match outcome.backup_dir {
                Some(dir) => println!(
                    "Imported config bundle from {} (backup: {})",
                    path.display(),
                    dir.display()
                ),
                None => println!("Imported config bundle from {}", path.display()),
            }
            Ok(())
        }
        Command::ExportProfile { id, path } => {
            let store = ConfigStore::user_default()?;
            store.export_profile(&id, &path)?;
            println!("Exported profile {id} to {}", path.display());
            Ok(())
        }
        Command::ImportProfile { path } => {
            let store = ConfigStore::user_default()?;
            let outcome = store.import_profile(&path)?;
            match (outcome.imported_profile, outcome.backup_dir) {
                (Some(id), Some(dir)) => println!(
                    "Imported profile {id} from {} (backup: {})",
                    path.display(),
                    dir.display()
                ),
                (Some(id), None) => {
                    println!("Imported profile {id} from {}", path.display())
                }
                _ => unreachable!("import_profile always returns an id"),
            }
            Ok(())
        }
        Command::ModelDownload { dir } => asr_cmd::cmd_model_download(dir),
        Command::AsrTest {
            wav,
            dir,
            language,
            correction,
        } => asr_cmd::cmd_asr_test(wav, dir, language, correction),
    }
}

fn cmd_scan() -> anyhow::Result<()> {
    let nodes = find_remote_nodes()?;
    if nodes.is_empty() {
        println!(
            "No Chromecast Remote found. Pair it via Bluetooth (hold Back+Home) and wake it up."
        );
        return Ok(());
    }
    for (path, id) in nodes {
        println!(
            "{} | {} | {:04x}:{:04x}",
            path.display(),
            id.name,
            id.vendor_id,
            id.product_id
        );
    }
    Ok(())
}

fn open_sources() -> anyhow::Result<Vec<(PathBuf, EvdevSource)>> {
    let nodes = find_remote_nodes()?;
    if nodes.is_empty() {
        anyhow::bail!("No Chromecast Remote found. Pair via Bluetooth (hold Back+Home) first.");
    }
    let mut sources = Vec::new();
    for (path, identity) in nodes {
        let source = EvdevSource::open(&path, identity)
            .with_context(|| format!("open/grab {}", path.display()))?;
        sources.push((path, source));
    }
    Ok(sources)
}

fn cmd_capture(learn: bool) -> anyhow::Result<()> {
    let stop = ctrlc_flag();
    let table = KeycodeTable::builtin();
    let sources = open_sources()?;
    let (tx, rx) = std::sync::mpsc::channel();

    for (path, mut source) in sources {
        let tx = tx.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match source.next_event() {
                    Ok(ev) => {
                        if tx.send((path.clone(), ev)).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            source.release_grab();
        });
    }
    drop(tx);

    if learn {
        println!("Learning mode: press remote buttons to print raw evdev codes (Ctrl+C to exit)");
    } else {
        println!("Listening to remote buttons (Ctrl+C to exit)");
    }
    let mut stdout = std::io::stdout();
    while let Ok((path, ev)) = rx.recv_timeout(Duration::from_millis(200)) {
        let mapped = table
            .lookup(ev.code)
            .map(|b| format!("{:?}", b))
            .unwrap_or_else(|| "Unmapped".into());
        let state = match ev.state {
            KeyState::Pressed => "DOWN",
            KeyState::Released => "UP  ",
            KeyState::Repeat => "RPT ",
        };
        writeln!(
            stdout,
            "[{path:?}] code={:>4} (0x{:03x}) {state} -> {mapped}",
            ev.code, ev.code
        )?;
        stdout.flush()?;
    }
    Ok(())
}

fn cmd_run() -> anyhow::Result<()> {
    let stop = ctrlc_flag();
    let store = ConfigStore::user_default()?;
    println!("Config dir: {}", store.root().display());
    let handle = sofadec_engine::spawn_linux_engine(store).context("start engine")?;
    println!("SofaDeck engine running (headless). Press Ctrl+C to stop.");

    let events = handle.events.clone();
    std::thread::spawn(move || {
        while let Ok(ev) = events.recv_blocking() {
            match ev {
                EngineEvent::DeviceConnected(id) => println!(
                    "[device] connected: {} ({:04x}:{:04x} @ {})",
                    id.name, id.vendor_id, id.product_id, id.path
                ),
                EngineEvent::DeviceLost(path) => println!("[device] lost: {path}"),
                EngineEvent::ProfileSwitched { name } => println!(
                    "[profile] active: {}",
                    name.unwrap_or_else(|| "Global".into())
                ),
                EngineEvent::WindowChanged(win) => println!(
                    "[window] active: {:?}",
                    win.map(|w| format!("{} ({})", w.process, w.wm_class))
                ),
                EngineEvent::ActionExecuted { label, .. } => tracing::debug!("action: {label}"),
                EngineEvent::VoiceCapture(v) => println!("[voice] {v:?}"),
                EngineEvent::VoiceModeChanged { button, mode } => {
                    println!("[voice] mode {} -> {}", button.label(), mode.label());
                }
                EngineEvent::VoiceSessionState(state) => {
                    tracing::debug!(?state, "voice session state changed");
                }
                EngineEvent::VirtualMicStatus(status) => {
                    println!("[vmic] {status:?}");
                }
                EngineEvent::BatteryLevel(level) => match level {
                    Some(pct) => println!("[battery] {pct}%"),
                    None => println!("[battery] unavailable"),
                },
                EngineEvent::AsrText {
                    button,
                    text,
                    injected,
                } => {
                    println!("[asr] button={button:?} injected={injected}: {text}");
                }
                EngineEvent::Error(msg) => eprintln!("[error] {msg}"),
                EngineEvent::Ready => tracing::info!("engine ready"),
            }
        }
    });

    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("Shutting down...");
    handle.shutdown();
    Ok(())
}

fn cmd_watch() -> anyhow::Result<()> {
    if sofadec_platform_linux::is_wayland_session() {
        anyhow::bail!("Wayland session detected: app profiles are only supported on X11 in v1.");
    }
    let mut tracker = X11WindowTracker::connect().context("connect X11")?;
    if let Some(win) = tracker.current() {
        println!("Current: {win:?}");
    }
    while let Some(win) = tracker.next_change() {
        println!("Changed: {win:?}");
    }
    Ok(())
}

fn cmd_inject_test() -> anyhow::Result<()> {
    let mut sink = UinputSink::new().context("create uinput device")?;
    println!("Created /dev/uinput virtual device. Sending Ctrl+Shift tap and 10px mouse nudge...");
    sink.tap_combo(&[OutKey::LeftCtrl, OutKey::LeftShift])?;
    sink.mouse_move(10, 10)?;
    std::thread::sleep(Duration::from_millis(250));
    println!("Done.");
    Ok(())
}

fn cmd_config_path() -> anyhow::Result<()> {
    let store = ConfigStore::user_default()?;
    let bindings = store.load_key_bindings()?;
    let profiles = store.load_profiles()?;
    store.save_key_bindings(&bindings)?;
    store.save_profiles(&profiles)?;
    println!("{}", store.root().display());
    println!(
        "  key_bindings.yaml: {}",
        store.key_bindings_path().display()
    );
    println!("  app_profiles.yaml: {}", store.profiles_path().display());
    println!("  settings.yaml: {}", store.settings_path().display());
    Ok(())
}
