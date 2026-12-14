use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;

use sha2::{Digest, Sha256};
use sofadec_platform_linux::asr::AsrError;
use sofadec_platform_linux::asr::model::{
    DownloadProgress, MODEL_FILE, MODEL_SHA256, ModelFetcher, ModelStatus, TOKENS_FILE,
    TOKENS_SHA256, UreqFetcher, hex_lower, inspect_model, install_model, model_paths,
};

#[test]
fn inspect_model_distinguishes_missing_incomplete_and_ready() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(inspect_model(Some(dir.path())), ModelStatus::Missing);

    let (model, tokens) = model_paths(Some(dir.path()));
    fs::write(&tokens, b"tokens").unwrap();
    assert_eq!(inspect_model(Some(dir.path())), ModelStatus::Incomplete);

    fs::write(&model, b"onnx").unwrap();
    assert_eq!(
        inspect_model(Some(dir.path())),
        ModelStatus::Ready { size_bytes: 4 }
    );
}

struct ScriptedFetcher {
    calls: Arc<Mutex<Vec<String>>>,
    fail_urls: Vec<String>,
}

impl ModelFetcher for ScriptedFetcher {
    fn fetch(
        &mut self,
        url: &str,
        dest_part: &Path,
        _expected_sha256: &str,
        on_bytes: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), AsrError> {
        self.calls.lock().unwrap().push(url.to_string());
        fs::write(dest_part, url.as_bytes()).map_err(|e| AsrError::Download(e.to_string()))?;
        on_bytes(url.len() as u64, Some(url.len() as u64));
        if self.fail_urls.iter().any(|prefix| url.starts_with(prefix)) {
            return Err(AsrError::Download(format!("mock failure for {url}")));
        }
        Ok(())
    }
}

#[test]
fn install_model_falls_back_across_sources_and_installs_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let mut fetcher = ScriptedFetcher {
        calls: Arc::new(Mutex::new(Vec::new())),
        fail_urls: vec!["https://s0".into()],
    };
    let calls = Arc::clone(&fetcher.calls);
    let sources = ["https://s0/base/", "https://s1/base", "https://s2/base"];
    let mut progress: Vec<DownloadProgress> = Vec::new();
    let cancel = AtomicBool::new(false);

    let installed = install_model(
        Some(dir.path()),
        &mut fetcher,
        &sources,
        &cancel,
        &mut |p| progress.push(p),
    )
    .unwrap();

    assert_eq!(installed, dir.path());
    assert_eq!(
        fs::read(dir.path().join(TOKENS_FILE)).unwrap(),
        b"https://s1/base/tokens.txt"
    );
    assert_eq!(
        fs::read(dir.path().join(MODEL_FILE)).unwrap(),
        b"https://s1/base/model.int8.onnx"
    );
    assert!(
        fs::read_dir(dir.path()).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".part")),
        "no .part files may remain after install"
    );
    assert_eq!(calls.lock().unwrap().len(), 4);
    assert_eq!(progress.len(), 4);
    assert_eq!(progress[0].source_index, 0);
    assert_eq!(progress[1].source_index, 1);

    let retry_calls = Arc::new(Mutex::new(Vec::new()));
    install_model(
        Some(dir.path()),
        &mut ScriptedFetcher {
            calls: Arc::clone(&retry_calls),
            fail_urls: vec![],
        },
        &sources,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        retry_calls.lock().unwrap().len(),
        2,
        "files failing pinned SHA-256 must be re-downloaded"
    );
}

#[test]
fn install_model_cleans_part_on_total_failure_and_honors_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let mut fetcher = ScriptedFetcher {
        calls: Arc::new(Mutex::new(Vec::new())),
        fail_urls: vec!["https://".into()],
    };
    let sources = ["https://s0", "https://s1", "https://s2"];
    let err = install_model(
        Some(dir.path()),
        &mut fetcher,
        &sources,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, AsrError::Download(_)));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

    let err = install_model(
        Some(dir.path()),
        &mut fetcher,
        &sources,
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(err, AsrError::Cancelled);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn ureq_fetcher_streams_http_and_verifies_sha256() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = b"sense-voice-test-payload".to_vec();
    let server_body = body.clone();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = [0u8; 1024];
            let _ = stream.read(&mut req).unwrap();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                server_body.len()
            )
            .unwrap();
            stream.write_all(&server_body).unwrap();
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let part = dir.path().join("file.part");
    let url = format!("http://{addr}/model");
    let expected = hex_lower(&Sha256::digest(&body));
    let mut fetcher = UreqFetcher::default();
    let mut last = None;
    fetcher
        .fetch(&url, &part, &expected, &mut |done, total| {
            last = Some((done, total));
        })
        .unwrap();
    assert_eq!(fs::read(&part).unwrap(), body);
    assert_eq!(last, Some((24, Some(24))));

    let err = fetcher
        .fetch(&url, &part, MODEL_SHA256, &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, AsrError::Checksum(_)));
    server.join().unwrap();
}

#[test]
fn pinned_hashes_have_expected_format() {
    assert_eq!(MODEL_SHA256.len(), 64);
    assert_eq!(TOKENS_SHA256.len(), 64);
}
