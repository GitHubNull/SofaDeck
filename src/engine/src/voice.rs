use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use directories::ProjectDirs;
use sofadec_core::ConfigStore;
use sofadec_platform::VoiceCaptureEvent;
use sofadec_platform_linux::atvv::{self, AudioSink, VoiceKeyEvent};
use sofadec_platform_linux::atvv_mic::VoiceBridgeHandle;
use sofadec_platform_linux::battery::BatterySink;
use sofadec_platform_linux::voice::{CaptureHandle, WorkerMsg, spawn_capture_worker};

pub(crate) fn default_recordings_dir(store: &ConfigStore) -> PathBuf {
    ProjectDirs::from("io", "sofadec", "sofadec")
        .map(|dirs| dirs.data_dir().join("recordings"))
        .unwrap_or_else(|| store.root().join("recordings"))
}

pub(crate) fn start_voice_pipeline(
    store: &ConfigStore,
    stop: Arc<AtomicBool>,
    on_key: impl Fn(VoiceKeyEvent) + Send + 'static,
    on_event: impl Fn(VoiceCaptureEvent) + Send + 'static,
    on_battery: impl Fn(Option<u8>) + Send + Sync + 'static,
) -> (Option<CaptureHandle>, VoiceBridgeHandle) {
    let settings = store.load_settings().unwrap_or_default();
    let capture = spawn_capture_worker(
        settings.voice_capture,
        default_recordings_dir(store),
        on_event,
    );
    let audio_tx = capture.sender();
    let sink: AudioSink = Arc::new(move |event| {
        let _ = audio_tx.send(WorkerMsg::Audio(event));
    });
    let battery_sink: BatterySink = Arc::new(on_battery);
    let bridge = atvv::spawn_voice_bridge(stop, on_key, Some(sink), Some(battery_sink));
    (Some(capture), bridge)
}
