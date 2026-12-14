//! SenseVoice int8 model management: pinned SHA-256, three-source fallback,
//! `.part` atomic install, and proxy-aware HTTPS download.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use directories::ProjectDirs;
use sha2::{Digest, Sha256};
use ureq::tls::{TlsConfig, TlsProvider};

use super::AsrError;

pub const MODEL_DIR_NAME: &str = "sense-voice-int8";
pub const MODEL_FILE: &str = "model.int8.onnx";
pub const TOKENS_FILE: &str = "tokens.txt";
pub const MODEL_SIZE_BYTES: u64 = 239_233_841;
pub const MODEL_SHA256: &str = "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51";
pub const TOKENS_SHA256: &str = "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc";

pub const MODEL_BASE_URLS: &[&str] = &[
    "https://hf-mirror.com/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main",
    "https://www.modelscope.cn/models/HZDavy/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/master",
    "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17/resolve/main",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelStatus {
    Missing,
    Incomplete,
    Ready { size_bytes: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadProgress {
    pub file_name: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub source_index: usize,
}

pub fn default_model_dir() -> PathBuf {
    ProjectDirs::from("io", "sofadec", "sofadec")
        .map(|dirs| dirs.data_dir().join("models").join(MODEL_DIR_NAME))
        .unwrap_or_else(|| PathBuf::from(MODEL_DIR_NAME))
}

pub fn model_paths(custom_dir: Option<&Path>) -> (PathBuf, PathBuf) {
    let base = custom_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(default_model_dir);
    (base.join(MODEL_FILE), base.join(TOKENS_FILE))
}

pub fn inspect_model(custom_dir: Option<&Path>) -> ModelStatus {
    let (model, tokens) = model_paths(custom_dir);
    let Ok(model_meta) = fs::metadata(&model) else {
        return if tokens.exists() {
            ModelStatus::Incomplete
        } else {
            ModelStatus::Missing
        };
    };
    if !tokens.is_file() || !model_meta.is_file() {
        return ModelStatus::Incomplete;
    }
    ModelStatus::Ready {
        size_bytes: model_meta.len(),
    }
}

pub fn sha256_file(path: &Path) -> Result<String, AsrError> {
    let mut file = fs::File::open(path).map_err(|err| AsrError::Download(err.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| AsrError::Download(err.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

pub fn verify_model(custom_dir: Option<&Path>) -> Result<(), AsrError> {
    let (model, tokens) = model_paths(custom_dir);
    if !model.is_file() || !tokens.is_file() {
        return Err(AsrError::ModelMissing);
    }
    if sha256_file(&tokens)? != TOKENS_SHA256 {
        return Err(AsrError::Checksum(TOKENS_FILE.into()));
    }
    if sha256_file(&model)? != MODEL_SHA256 {
        return Err(AsrError::Checksum(MODEL_FILE.into()));
    }
    Ok(())
}

pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub trait ModelFetcher: Send {
    fn fetch(
        &mut self,
        url: &str,
        dest_part: &Path,
        expected_sha256: &str,
        on_bytes: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), AsrError>;
}

#[derive(Debug)]
pub struct UreqFetcher {
    agent: ureq::Agent,
}

impl Default for UreqFetcher {
    fn default() -> Self {
        // ureq 3.6 defaults TlsProvider to Rustls even when only native-tls is enabled.
        let config = ureq::Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .build(),
            )
            .proxy(ureq::Proxy::try_from_env())
            .timeout_connect(Some(Duration::from_secs(20)))
            .build();
        Self {
            agent: config.new_agent(),
        }
    }
}

impl ModelFetcher for UreqFetcher {
    fn fetch(
        &mut self,
        url: &str,
        dest_part: &Path,
        expected_sha256: &str,
        on_bytes: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), AsrError> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|err| AsrError::Download(format!("{url}: {err}")))?;
        let total = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let mut reader = response.body_mut().as_reader();
        let mut file =
            fs::File::create(dest_part).map_err(|err| AsrError::Download(err.to_string()))?;
        let mut hasher = Sha256::new();
        let mut downloaded = 0u64;
        let mut buf = [0u8; 256 * 1024];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|err| AsrError::Download(format!("{url}: {err}")))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .map_err(|err| AsrError::Download(err.to_string()))?;
            hasher.update(&buf[..n]);
            downloaded += n as u64;
            on_bytes(downloaded, total);
        }
        file.sync_all()
            .map_err(|err| AsrError::Download(err.to_string()))?;
        if hex_lower(&hasher.finalize()) != expected_sha256 {
            return Err(AsrError::Checksum(
                dest_part
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| url.to_string()),
            ));
        }
        Ok(())
    }
}

pub fn install_model(
    custom_dir: Option<&Path>,
    fetcher: &mut dyn ModelFetcher,
    sources: &[&str],
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(DownloadProgress),
) -> Result<PathBuf, AsrError> {
    let (model_path, tokens_path) = model_paths(custom_dir);
    let base = model_path
        .parent()
        .ok_or_else(|| AsrError::Download("invalid model directory".into()))?;
    fs::create_dir_all(base).map_err(|err| AsrError::Download(err.to_string()))?;

    for (file_name, target, expected, size) in [
        (TOKENS_FILE, &tokens_path, TOKENS_SHA256, 315_894u64),
        (MODEL_FILE, &model_path, MODEL_SHA256, MODEL_SIZE_BYTES),
    ] {
        if target.is_file() && sha256_file(target)? == expected {
            continue;
        }
        if target.exists() {
            let _ = fs::remove_file(target);
        }
        let part = target.with_extension(format!(
            "{}part",
            target
                .extension()
                .map(|e| format!("{}.", e.to_string_lossy()))
                .unwrap_or_default()
        ));
        let mut installed = false;
        let mut last_err = AsrError::Download("no sources configured".into());
        for (source_index, base_url) in sources.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                let _ = fs::remove_file(&part);
                return Err(AsrError::Cancelled);
            }
            let url = format!("{}/{file_name}", base_url.trim_end_matches('/'));
            let result = fetcher.fetch(&url, &part, expected, &mut |downloaded_bytes, total| {
                on_progress(DownloadProgress {
                    file_name,
                    downloaded_bytes,
                    total_bytes: total.or(Some(size)),
                    source_index,
                });
            });
            match result {
                Ok(()) => {
                    fs::rename(&part, target).map_err(|err| AsrError::Download(err.to_string()))?;
                    installed = true;
                    break;
                }
                Err(err) => {
                    let _ = fs::remove_file(&part);
                    last_err = err;
                }
            }
        }
        if !installed {
            return Err(last_err);
        }
    }
    Ok(base.to_path_buf())
}

pub fn remove_model(custom_dir: Option<&Path>) -> Result<(), AsrError> {
    let (model, tokens) = model_paths(custom_dir);
    for path in [model, tokens] {
        if path.exists() {
            fs::remove_file(&path).map_err(|err| AsrError::Download(err.to_string()))?;
        }
    }
    Ok(())
}
