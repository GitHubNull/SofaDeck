//! PulseAudio / PipeWire virtual microphone backed by `module-pipe-source`.
//!
//! Loads a `module-pipe-source` reading raw s16le mono 16 kHz from a private
//! FIFO and streams real-time ATVV PCM into it. Dropping [`VirtualMic`] stops
//! the writer, unloads the Pulse module, and removes the FIFO.

use std::ffi::CString;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::io::FromRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use sofadec_core::VirtualMicSettings;
use sofadec_platform::PlatformError;

use crate::voice::PcmChunk;
use crate::voice::resample::LinearResampler;

pub const VMIC_SAMPLE_RATE: u32 = 16_000;
pub const VMIC_CHANNEL_CAPACITY: usize = 32;
pub const PACTL_TIMEOUT: Duration = Duration::from_secs(3);
const FIFO_POLL_INTERVAL: Duration = Duration::from_millis(100);
const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualMicStatus {
    Disabled,
    Running { source_name: String },
    Failed(String),
}

pub fn sanitize_source_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(32)
        .collect();
    if cleaned.is_empty() {
        "sofadec_mic".to_string()
    } else {
        cleaned
    }
}

pub fn default_runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir).join("sofadec"),
        None => std::env::temp_dir().join(format!("sofadec-{}", unsafe { libc::getuid() })),
    }
}

pub fn pipe_source_args(source_name: &str, fifo: &Path) -> Vec<String> {
    let name = sanitize_source_name(source_name);
    // Without a unique media.name, WirePlumber shares the hardcoded "pipe"
    // restore entry across all pipe sources (leaving new mics muted at 88%).
    // node.driver=false keeps this 16 kHz FIFO from seizing the 48 kHz graph clock.
    let props = format!(
        "source_properties=\"device.description=\\\"SofaDeck Microphone\\\" device.class=microphone media.name={name} node.driver=false priority.driver=0\""
    );
    vec![
        "load-module".into(),
        "module-pipe-source".into(),
        format!("source_name={name}"),
        format!("file={}", fifo.display()),
        "format=s16le".into(),
        "channels=1".into(),
        format!("rate={VMIC_SAMPLE_RATE}"),
        props,
    ]
}

pub fn set_source_mute_args(source_name: &str, muted: bool) -> Vec<String> {
    vec![
        "set-source-mute".into(),
        sanitize_source_name(source_name),
        if muted { "1".into() } else { "0".into() },
    ]
}

pub fn set_source_volume_args(source_name: &str, percent: u8) -> Vec<String> {
    vec![
        "set-source-volume".into(),
        sanitize_source_name(source_name),
        format!("{}%", percent.min(100)),
    ]
}

pub fn unload_module_args(module_id: u32) -> Vec<String> {
    vec!["unload-module".into(), module_id.to_string()]
}

pub trait PactlRunner: Send {
    fn load_pipe_source(&mut self, args: &[String]) -> Result<u32, PlatformError>;
    fn set_source_mute(&mut self, source_name: &str, muted: bool) -> Result<(), PlatformError>;
    fn set_source_volume(&mut self, source_name: &str, percent: u8) -> Result<(), PlatformError>;
    fn unload_module(&mut self, module_id: u32) -> Result<(), PlatformError>;
}

#[derive(Debug, Default)]
pub struct SystemPactl;

pub fn run_command_with_timeout(
    program: &str,
    args: &[String],
    timeout: Duration,
) -> Result<Output, PlatformError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| PlatformError::Other(format!("无法执行 {program}: {err}")))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child.wait_with_output().map_err(|err| {
                    PlatformError::Other(format!("读取 {program} 输出失败: {err}"))
                });
            }
            Ok(None) if started.elapsed() < timeout => {
                thread::sleep(PROCESS_POLL_INTERVAL);
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PlatformError::Other(format!(
                    "{program} 执行超时（{}ms）",
                    timeout.as_millis()
                )));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PlatformError::Other(format!("等待 {program} 失败: {err}")));
            }
        }
    }
}

fn pactl_output(args: &[String]) -> Result<Output, PlatformError> {
    run_command_with_timeout("pactl", args, PACTL_TIMEOUT)
}

fn ensure_pactl_success(output: &Output, action: &str) -> Result<(), PlatformError> {
    if output.status.success() {
        return Ok(());
    }
    Err(PlatformError::Other(format!(
        "pactl {action} 失败: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

impl PactlRunner for SystemPactl {
    fn load_pipe_source(&mut self, args: &[String]) -> Result<u32, PlatformError> {
        let output = pactl_output(args)?;
        ensure_pactl_success(&output, "load-module")?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        stdout
            .trim()
            .parse::<u32>()
            .map_err(|err| PlatformError::Other(format!("无法解析 pactl 模块编号: {err}")))
    }

    fn set_source_mute(&mut self, source_name: &str, muted: bool) -> Result<(), PlatformError> {
        let output = pactl_output(&set_source_mute_args(source_name, muted))?;
        ensure_pactl_success(&output, "set-source-mute")
    }

    fn set_source_volume(&mut self, source_name: &str, percent: u8) -> Result<(), PlatformError> {
        let output = pactl_output(&set_source_volume_args(source_name, percent))?;
        ensure_pactl_success(&output, "set-source-volume")
    }

    fn unload_module(&mut self, module_id: u32) -> Result<(), PlatformError> {
        let output = pactl_output(&unload_module_args(module_id))?;
        ensure_pactl_success(&output, "unload-module")
    }
}

pub struct VirtualMic {
    source_name: String,
    module_id: u32,
    fifo_path: PathBuf,
    tx: Option<mpsc::SyncSender<PcmChunk>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    runner: Box<dyn PactlRunner>,
}

impl VirtualMic {
    pub fn start(cfg: &VirtualMicSettings) -> Result<Self, PlatformError> {
        Self::start_with(
            cfg,
            Box::new(SystemPactl),
            default_runtime_dir().join("mic.fifo"),
        )
    }

    pub fn start_with(
        cfg: &VirtualMicSettings,
        mut runner: Box<dyn PactlRunner>,
        fifo_path: PathBuf,
    ) -> Result<Self, PlatformError> {
        let source_name = sanitize_source_name(&cfg.source_name);
        create_fifo(&fifo_path)?;
        let args = pipe_source_args(&source_name, &fifo_path);
        let module_id = match runner.load_pipe_source(&args) {
            Ok(id) => id,
            Err(err) => {
                let _ = fs::remove_file(&fifo_path);
                return Err(err);
            }
        };
        if let Err(err) = runner
            .set_source_mute(&source_name, false)
            .and_then(|_| runner.set_source_volume(&source_name, 100))
        {
            tracing::warn!(?err, "failed to initialize virtual mic volume/mute");
        }

        let (tx, rx) = mpsc::sync_channel(VMIC_CHANNEL_CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread_fifo = fifo_path.clone();
        let join = thread::Builder::new()
            .name("sofadec-vmic".into())
            .spawn(move || run_fifo_writer(rx, thread_stop, thread_fifo))
            .map_err(|err| {
                let _ = runner.unload_module(module_id);
                let _ = fs::remove_file(&fifo_path);
                PlatformError::Other(format!("启动虚拟麦写入线程失败: {err}"))
            })?;

        Ok(Self {
            source_name,
            module_id,
            fifo_path,
            tx: Some(tx),
            stop,
            join: Some(join),
            runner,
        })
    }

    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    pub fn module_id(&self) -> u32 {
        self.module_id
    }

    pub fn fifo_path(&self) -> &Path {
        &self.fifo_path
    }

    pub fn sender(&self) -> mpsc::SyncSender<PcmChunk> {
        self.tx
            .as_ref()
            .expect("virtual mic sender is only taken on drop")
            .clone()
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        let _ = self.runner.unload_module(self.module_id);
        let _ = fs::remove_file(&self.fifo_path);
    }
}

impl Drop for VirtualMic {
    fn drop(&mut self) {
        self.stop();
    }
}

fn create_fifo(path: &Path) -> Result<(), PlatformError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| PlatformError::Other(format!("创建虚拟麦目录失败: {err}")))?;
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.file_type().is_fifo() {
            return Err(PlatformError::Other(format!(
                "虚拟麦 FIFO 路径被非管道文件占用: {}",
                path.display()
            )));
        }
        fs::remove_file(path)
            .map_err(|err| PlatformError::Other(format!("清理旧 FIFO 失败: {err}")))?;
    }
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| PlatformError::Other("FIFO 路径包含 NUL 字节".into()))?;
    if unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) } != 0 {
        return Err(PlatformError::Other(format!(
            "mkfifo 失败: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

fn open_fifo_writer(path: &Path) -> Option<File> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let fd = unsafe {
        libc::open(
            c_path.as_ptr(),
            libc::O_WRONLY | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return None;
    }
    // Once a reader is attached, blocking writes let the sound server pace us.
    unsafe { libc::fcntl(fd, libc::F_SETFL, 0) };
    Some(unsafe { File::from_raw_fd(fd) })
}

fn run_fifo_writer(rx: mpsc::Receiver<PcmChunk>, stop: Arc<AtomicBool>, fifo: PathBuf) {
    let mut writer: Option<File> = None;
    let mut resampler: Option<LinearResampler> = None;
    let mut pcm = Vec::new();
    let mut bytes = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        if writer.is_none() {
            writer = open_fifo_writer(&fifo);
        }
        match rx.recv_timeout(FIFO_POLL_INTERVAL) {
            Ok(chunk) => {
                if chunk.samples.is_empty() {
                    continue;
                }
                let Some(out_file) = writer.as_mut() else {
                    continue;
                };
                bytes.clear();
                if chunk.sample_rate == VMIC_SAMPLE_RATE {
                    for &sample in &chunk.samples {
                        bytes.extend_from_slice(&sample.to_le_bytes());
                    }
                } else {
                    if resampler
                        .as_ref()
                        .is_none_or(|r| r.from_rate() != chunk.sample_rate)
                    {
                        resampler = Some(LinearResampler::new(chunk.sample_rate, VMIC_SAMPLE_RATE));
                    }
                    pcm.clear();
                    resampler
                        .as_mut()
                        .expect("resampler initialized above")
                        .push(&chunk.samples, &mut pcm);
                    for &sample in &pcm {
                        bytes.extend_from_slice(&sample.to_le_bytes());
                    }
                }
                if let Err(err) = out_file.write_all(&bytes) {
                    tracing::debug!(?err, "virtual mic FIFO write failed; will reopen");
                    writer = None;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}
