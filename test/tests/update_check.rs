use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use sha2::{Digest, Sha256};
use sofadec_core::SettingsDoc;
use sofadec_platform_linux::asr::model::hex_lower;
use sofadec_platform_linux::update::{
    AUTO_CHECK_INTERVAL_SECS, SemVersion, UpdateError, UpdateFetcher, UreqUpdateFetcher,
    build_github_agent, download_release_package, expected_sha256_from_sums, fetch_latest_release,
    is_update_available, parse_latest_release, should_auto_check,
};

fn sample_release_json(tag: &str, prerelease: bool, draft: bool) -> String {
    format!(
        r###"{{
  "tag_name": "{tag}",
  "name": "SofaDeck {tag}",
  "body": "## 本版变更\n- 电量显示",
  "html_url": "https://github.com/GitHubNull/SofaDeck/releases/tag/{tag}",
  "draft": {draft},
  "prerelease": {prerelease},
  "assets": [
    {{
      "name": "sofadec-{}-linux-x86_64.tar.gz",
      "browser_download_url": "https://github.com/GitHubNull/SofaDeck/releases/download/{tag}/sofadec-{}-linux-x86_64.tar.gz",
      "size": 54382136
    }},
    {{
      "name": "SHA256SUMS",
      "browser_download_url": "https://github.com/GitHubNull/SofaDeck/releases/download/{tag}/SHA256SUMS",
      "size": 100
    }}
  ]
}}"###,
        tag.trim_start_matches('v'),
        tag.trim_start_matches('v')
    )
}

#[test]
fn semver_parses_v_prefix_and_orders_prereleases_below_stable() {
    let v042 = SemVersion::parse("v0.4.2").unwrap();
    let v043_alpha = SemVersion::parse("0.4.3-alpha.2").unwrap();
    let v043_rc1 = SemVersion::parse("v0.4.3-rc.1").unwrap();
    let v043_rc2 = SemVersion::parse("v0.4.3-rc.2").unwrap();
    let v043 = SemVersion::parse("0.4.3").unwrap();
    let v050 = SemVersion::parse("v0.5.0").unwrap();

    assert!(v042 < v043_alpha);
    assert!(v043_alpha < v043_rc1);
    assert!(v043_rc1 < v043_rc2);
    assert!(v043_rc2 < v043);
    assert!(v043 < v050);
    assert_eq!(v043.to_string(), "0.4.3");
    assert_eq!(v043_rc1.to_string(), "0.4.3-rc.1");
    assert_eq!(
        SemVersion::parse("1.2.3+build.5").unwrap().to_string(),
        "1.2.3"
    );

    for bad in [
        "", "v", "1.2", "1.2.3.4", "01.2.3", "1.2.3-", "abc", "1.2.3-?",
    ] {
        assert!(SemVersion::parse(bad).is_err(), "rejected {bad}");
    }
}

#[test]
fn parses_github_latest_release_fixture() {
    let release = parse_latest_release(&sample_release_json("v0.4.3", false, false)).unwrap();
    assert_eq!(release.tag, "v0.4.3");
    assert_eq!(release.version, SemVersion::parse("0.4.3").unwrap());
    assert!(!release.prerelease);
    let pkg = release.package.as_ref().unwrap();
    assert_eq!(pkg.name, "sofadec-0.4.3-linux-x86_64.tar.gz");
    assert_eq!(pkg.size, 54_382_136);
    assert_eq!(release.sums.as_ref().unwrap().name, "SHA256SUMS");

    assert!(!is_update_available("0.4.3", &release));
    assert!(!is_update_available("v0.4.3", &release));
    assert!(is_update_available("0.4.2", &release));
    assert!(is_update_available("0.4.3-rc.1", &release));
    assert!(!is_update_available("0.5.0", &release));

    assert!(parse_latest_release(&sample_release_json("v0.4.3", false, true)).is_err());
    assert!(parse_latest_release("not json").is_err());
}

#[test]
fn auto_check_runs_once_per_day_when_enabled() {
    let day = AUTO_CHECK_INTERVAL_SECS;
    assert!(should_auto_check(true, None, 1_000_000));
    assert!(!should_auto_check(false, None, 1_000_000));
    assert!(!should_auto_check(
        true,
        Some(1_000_000),
        1_000_000 + day - 1
    ));
    assert!(should_auto_check(true, Some(1_000_000), 1_000_000 + day));
    assert!(should_auto_check(true, Some(1_000_000), 500_000));
}

#[test]
fn settings_default_enables_daily_auto_check() {
    let settings = SettingsDoc::default();
    assert!(settings.update.auto_check);
    assert_eq!(settings.update.last_checked_at, None);

    let legacy = "schema_version: 1\ntray:\n  enabled: true\n";
    let loaded: SettingsDoc = serde_yaml::from_str(legacy).unwrap();
    assert!(loaded.update.auto_check);
}

#[test]
fn github_agent_uses_native_tls_and_env_proxy() {
    let proxy = ureq::Proxy::new("http://127.0.0.1:7890").unwrap();
    let agent = build_github_agent(Some(proxy));
    assert_eq!(
        agent.config().proxy().map(|p| p.uri().to_string()),
        Some("http://127.0.0.1:7890/".to_string())
    );
    let direct = build_github_agent(None);
    assert!(direct.config().proxy().is_none());
}

#[test]
fn sha256sums_parser_handles_binary_marker_and_missing_entry() {
    let sums = "7abc880b8a4e53ad4f926a354ab8c3d34a66090de8ea44928e651396c24ca55e *sofadec-0.4.3-linux-x86_64.tar.gz\n\
                0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  other.tar.gz\n";
    assert_eq!(
        expected_sha256_from_sums(sums, "sofadec-0.4.3-linux-x86_64.tar.gz").unwrap(),
        "7abc880b8a4e53ad4f926a354ab8c3d34a66090de8ea44928e651396c24ca55e"
    );
    assert!(expected_sha256_from_sums(sums, "missing.tar.gz").is_err());
    assert!(expected_sha256_from_sums("badhash file.tar.gz", "file.tar.gz").is_err());
}

struct MockUpdateFetcher {
    json: String,
    sums: String,
    payload: Vec<u8>,
}

impl UpdateFetcher for MockUpdateFetcher {
    fn get_text(&mut self, url: &str, _max: u64) -> Result<String, UpdateError> {
        if url.ends_with("SHA256SUMS") {
            Ok(self.sums.clone())
        } else {
            Ok(self.json.clone())
        }
    }

    fn download(
        &mut self,
        _url: &str,
        dest_part: &Path,
        cancel: &AtomicBool,
        on_bytes: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), UpdateError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(UpdateError::Cancelled);
        }
        fs::write(dest_part, &self.payload).unwrap();
        on_bytes(self.payload.len() as u64, Some(self.payload.len() as u64));
        Ok(())
    }
}

#[test]
fn download_verifies_sha256_and_cleans_part_on_mismatch_or_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let payload = b"sofadec-0.4.3-release-tarball".to_vec();
    let good_hash = hex_lower(&Sha256::digest(&payload));
    let json = sample_release_json("v0.4.3", false, false);
    let release = parse_latest_release(&json).unwrap();

    let mut fetcher = MockUpdateFetcher {
        json: json.clone(),
        sums: format!("{good_hash}  sofadec-0.4.3-linux-x86_64.tar.gz\n"),
        payload: payload.clone(),
    };
    let fetched = fetch_latest_release(&mut fetcher).unwrap();
    let mut progress = Vec::new();
    let path = download_release_package(
        &mut fetcher,
        &fetched,
        dir.path(),
        &AtomicBool::new(false),
        &mut |done, total| progress.push((done, total)),
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), payload);
    let len = payload.len() as u64;
    assert_eq!(progress, vec![(len, Some(len))]);

    let mut bad = MockUpdateFetcher {
        json: json.clone(),
        sums: format!("{}  sofadec-0.4.3-linux-x86_64.tar.gz\n", "0".repeat(64)),
        payload: b"tampered".to_vec(),
    };
    let bad_dir = dir.path().join("bad");
    let err = download_release_package(
        &mut bad,
        &release,
        &bad_dir,
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(err, UpdateError::Checksum(_)));
    let files: Vec<_> = fs::read_dir(bad_dir.join("0.4.3")).unwrap().collect();
    assert!(files.is_empty(), ".part removed on checksum mismatch");

    let mut no_sums = release.clone();
    no_sums.sums = None;
    let err = download_release_package(
        &mut fetcher,
        &no_sums,
        dir.path(),
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(err, UpdateError::Checksum(_)));

    let err = download_release_package(
        &mut fetcher,
        &release,
        dir.path(),
        &AtomicBool::new(true),
        &mut |_, _| {},
    )
    .unwrap_err();
    assert!(matches!(err, UpdateError::Cancelled));
}

#[test]
fn ureq_update_fetcher_reads_local_http_json() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = sample_release_json("v0.4.3", false, false);
    let server_body = body.clone();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut raw = Vec::new();
        let mut buf = [0u8; 512];
        while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        let req_text = String::from_utf8_lossy(&raw).to_ascii_lowercase();
        assert!(
            req_text.contains("user-agent: sofadeck-updater/"),
            "unexpected request headers: {req_text}"
        );
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            server_body.len(),
            server_body
        )
        .unwrap();
    });

    let mut fetcher = UreqUpdateFetcher::new(build_github_agent(None));
    let text = fetcher
        .get_text(&format!("http://{addr}/latest"), 1024 * 1024)
        .unwrap();
    let release = parse_latest_release(&text).unwrap();
    assert_eq!(release.tag, "v0.4.3");
    server.join().unwrap();
}

fn serve_once(status_line: &str, extra_headers: &str, body: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let status_line = status_line.to_string();
    let extra_headers = extra_headers.to_string();
    let body = body.to_string();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let mut raw = Vec::new();
        while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        write!(
            stream,
            "{status_line}\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    format!("http://{addr}/latest")
}

#[test]
fn ureq_fetcher_classifies_rate_limit_and_private_repo_404() {
    let url = serve_once(
        "HTTP/1.1 403 Forbidden",
        "x-ratelimit-remaining: 0\r\n",
        "rate limited",
    );
    let err = UreqUpdateFetcher::default()
        .get_text(&url, 1024)
        .unwrap_err();
    assert!(matches!(err, UpdateError::RateLimited), "got {err:?}");

    let url = serve_once("HTTP/1.1 404 Not Found", "", "Not Found");
    let err = UreqUpdateFetcher::default()
        .get_text(&url, 1024)
        .unwrap_err();
    assert!(matches!(err, UpdateError::NotFound), "got {err:?}");

    let url = serve_once("HTTP/1.1 500 Internal Server Error", "", "oops");
    let err = UreqUpdateFetcher::default()
        .get_text(&url, 1024)
        .unwrap_err();
    assert!(matches!(err, UpdateError::Network(_)), "got {err:?}");
}

/// Live GitHub Releases check through the environment proxy (e.g. 127.0.0.1:7890).
/// While the repository is private or the shared proxy exit exhausts the
/// unauthenticated 60 req/h quota, GitHub answers 404 / 403 — both must map to
/// their dedicated error variants rather than panicking or misparsing.
#[test]
#[ignore = "requires network access to api.github.com"]
fn live_github_latest_release_has_linux_package_and_sums() {
    match fetch_latest_release(&mut UreqUpdateFetcher::default()) {
        Ok(release) => {
            eprintln!(
                "latest GitHub release: {} (package={:?}, sums={:?})",
                release.tag,
                release.package.as_ref().map(|p| &p.name),
                release.sums.as_ref().map(|s| &s.name)
            );
            assert!(release.version >= SemVersion::parse("0.4.2").unwrap());
            assert!(
                release.package.is_some(),
                "release must carry Linux tarball"
            );
            assert!(release.sums.is_some(), "release must carry SHA256SUMS");
        }
        Err(err @ (UpdateError::RateLimited | UpdateError::NotFound)) => {
            eprintln!("GitHub anonymous check unavailable ({err}); error mapping verified");
        }
        Err(err) => panic!("unexpected GitHub update check error: {err:?}"),
    }
}
