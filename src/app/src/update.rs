use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use sofadec_platform_linux::opener::show_recording_in_folder;
use sofadec_platform_linux::update::{
    ReleaseInfo, UpdateError, UreqUpdateFetcher, default_updates_dir, download_release_package,
    fetch_latest_release, is_update_available, should_auto_check,
};

use crate::app::DeckApp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading {
        release: ReleaseInfo,
        downloaded: u64,
        total: Option<u64>,
    },
    Downloaded {
        release: ReleaseInfo,
        path: PathBuf,
    },
    Failed(String),
}

impl UpdateUiState {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading { .. })
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

enum UpdateWorkerMsg {
    Checked {
        manual: bool,
        result: Result<Box<ReleaseInfo>, UpdateError>,
    },
    Progress {
        downloaded: u64,
        total: Option<u64>,
    },
    Downloaded(Result<PathBuf, UpdateError>),
}

impl DeckApp {
    pub fn maybe_auto_check_updates(&mut self, cx: &mut Context<Self>) {
        let now = unix_now();
        if !should_auto_check(
            self.settings.update.auto_check,
            self.settings.update.last_checked_at,
            now,
        ) {
            return;
        }
        // Stamp before networking so a failed check still runs at most once/day.
        self.settings.update.last_checked_at = Some(now);
        self.persist_settings(cx);
        self.spawn_update_check(false, cx);
    }

    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.spawn_update_check(true, cx);
    }

    pub fn set_update_auto_check(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.update.auto_check = enabled;
        self.persist_settings(cx);
    }

    fn spawn_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_state.is_busy() {
            return;
        }
        self.update_state = UpdateUiState::Checking;
        let (tx, rx) = async_channel::bounded(8);
        let spawned = std::thread::Builder::new()
            .name("sofadec-update-check".into())
            .spawn(move || {
                let result = fetch_latest_release(&mut UreqUpdateFetcher::default()).map(Box::new);
                let _ = tx.send_blocking(UpdateWorkerMsg::Checked { manual, result });
            });
        if let Err(err) = spawned {
            self.update_state = UpdateUiState::Failed(format!("无法启动检查线程: {err}"));
            return;
        }
        cx.spawn(async move |this, cx| {
            if let Ok(UpdateWorkerMsg::Checked { manual, result }) = rx.recv().await {
                let _ = this.update(cx, |this, cx| {
                    this.finish_update_check(manual, result);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn finish_update_check(&mut self, manual: bool, result: Result<Box<ReleaseInfo>, UpdateError>) {
        match result {
            Ok(release) if is_update_available(env!("CARGO_PKG_VERSION"), &release) => {
                if !manual {
                    self.pending_toast = Some(format!(
                        "发现新版本 {}，可在「关于」页查看并下载",
                        release.tag
                    ));
                }
                self.update_state = UpdateUiState::Available(*release);
            }
            Ok(_) if manual => {
                self.update_state = UpdateUiState::UpToDate;
            }
            Ok(_) => {
                self.update_state = UpdateUiState::Idle;
            }
            Err(err) if manual => {
                self.update_state = UpdateUiState::Failed(err.to_string());
            }
            Err(err) => {
                tracing::debug!("automatic update check failed: {err}");
                self.update_state = UpdateUiState::Idle;
            }
        }
    }

    pub fn download_available_update(&mut self, cx: &mut Context<Self>) {
        let UpdateUiState::Available(release) = &self.update_state else {
            return;
        };
        if self.update_download_cancel.is_some() {
            return;
        }
        let release = release.clone();
        let total = release.package.as_ref().map(|p| p.size);
        let cancel = Arc::new(AtomicBool::new(false));
        self.update_download_cancel = Some(cancel.clone());
        self.update_state = UpdateUiState::Downloading {
            release: release.clone(),
            downloaded: 0,
            total,
        };
        let (tx, rx) = async_channel::bounded(64);
        let spawned = std::thread::Builder::new()
            .name("sofadec-update-download".into())
            .spawn(move || {
                let result = download_release_package(
                    &mut UreqUpdateFetcher::default(),
                    &release,
                    &default_updates_dir(),
                    &cancel,
                    &mut |downloaded, total| {
                        let _ = tx.try_send(UpdateWorkerMsg::Progress { downloaded, total });
                    },
                );
                let _ = tx.send_blocking(UpdateWorkerMsg::Downloaded(result));
            });
        if let Err(err) = spawned {
            self.update_download_cancel = None;
            self.update_state = UpdateUiState::Failed(format!("无法启动下载线程: {err}"));
            return;
        }
        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let is_done = matches!(msg, UpdateWorkerMsg::Downloaded(_));
                let closed = this
                    .update(cx, |this, cx| {
                        this.handle_update_download_msg(msg);
                        cx.notify();
                    })
                    .is_err();
                if closed || is_done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn handle_update_download_msg(&mut self, msg: UpdateWorkerMsg) {
        match msg {
            UpdateWorkerMsg::Progress { downloaded, total } => {
                if let UpdateUiState::Downloading {
                    downloaded: current,
                    total: current_total,
                    ..
                } = &mut self.update_state
                {
                    *current = downloaded;
                    if total.is_some() {
                        *current_total = total;
                    }
                }
            }
            UpdateWorkerMsg::Downloaded(result) => {
                self.update_download_cancel = None;
                let previous = std::mem::replace(&mut self.update_state, UpdateUiState::Idle);
                let release = match previous {
                    UpdateUiState::Downloading { release, .. } => Some(release),
                    _ => None,
                };
                self.update_state = match (result, release) {
                    (Ok(path), Some(release)) => UpdateUiState::Downloaded { release, path },
                    (Err(UpdateError::Cancelled), Some(release)) => {
                        UpdateUiState::Available(release)
                    }
                    (Err(err), _) => UpdateUiState::Failed(err.to_string()),
                    (Ok(_), None) => UpdateUiState::Idle,
                };
            }
            UpdateWorkerMsg::Checked { .. } => {}
        }
    }

    pub fn cancel_update_download(&mut self) {
        if let Some(cancel) = &self.update_download_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn open_update_release_page(&self, url: &str) {
        if url.starts_with("https://github.com/GitHubNull/SofaDeck/releases/") {
            let _ = std::process::Command::new("xdg-open").arg(url).spawn();
        }
    }

    pub fn open_downloaded_update(&self) {
        if let UpdateUiState::Downloaded { path, .. } = &self.update_state {
            show_recording_in_folder(path);
        }
    }

    #[doc(hidden)]
    pub fn set_update_state_for_test(&mut self, state: UpdateUiState) {
        self.update_state = state;
    }
}
