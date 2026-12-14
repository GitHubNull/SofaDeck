//! GitHub Releases update check and verified package download.
//!
//! Checks `GitHubNull/SofaDeck` `releases/latest` at most once per day (plus
//! manual checks), honors `HTTPS_PROXY`/`HTTP_PROXY`, and only downloads the
//! release tarball after verifying it against the release's `SHA256SUMS`.
//! Never replaces the running binary automatically.

use std::cmp::Ordering;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::Duration;

use directories::ProjectDirs;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use ureq::tls::{TlsConfig, TlsProvider};

use crate::asr::model::hex_lower;

pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/GitHubNull/SofaDeck/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/GitHubNull/SofaDeck/releases/latest";
pub const SHA256SUMS_FILE: &str = "SHA256SUMS";
pub const AUTO_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
pub const MAX_RELEASE_JSON_BYTES: u64 = 1024 * 1024;
const USER_AGENT: &str = concat!("SofaDeck-Updater/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("网络请求失败: {0}")]
    Network(String),
    #[error("GitHub API 访问频率已达上限，请稍后重试或切换代理出口")]
    RateLimited,
    #[error("未找到公开发布（仓库尚未公开或暂无 Release）")]
    NotFound,
    #[error("发布信息无效: {0}")]
    InvalidRelease(String),
    #[error("该版本没有可用的 Linux 更新包")]
    NoPackage,
    #[error("已取消")]
    Cancelled,
    #[error("SHA-256 校验失败: {0}")]
    Checksum(String),
    #[error("文件读写失败: {0}")]
    Io(String),
}

fn http_status_error(status: u16, rate_remaining: Option<&str>, url: &str) -> Option<UpdateError> {
    if (200..300).contains(&status) {
        return None;
    }
    if status == 429 || (status == 403 && rate_remaining == Some("0")) {
        return Some(UpdateError::RateLimited);
    }
    if status == 404 {
        return Some(UpdateError::NotFound);
    }
    Some(UpdateError::Network(format!("HTTP {status}: {url}")))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreId {
    Num(u64),
    Alpha(String),
}

/// Semantic version (`v` tag prefix tolerated); a stable release sorts above
/// any of its prereleases (`1.0.0 > 1.0.0-rc.1 > 1.0.0-alpha.2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pre: Vec<PreId>,
}

impl SemVersion {
    pub fn parse(raw: &str) -> Result<Self, UpdateError> {
        let text = raw.trim();
        let text = text
            .strip_prefix('v')
            .or_else(|| text.strip_prefix('V'))
            .unwrap_or(text);
        let without_build = text.split_once('+').map_or(text, |(core, _)| core);
        let (core, pre) = match without_build.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, pre),
            Some(_) => return Err(UpdateError::InvalidRelease(format!("非法版本号: {raw}"))),
            None => (without_build, ""),
        };
        let nums: Vec<&str> = core.split('.').collect();
        if nums.len() != 3 || nums.iter().any(|p| !is_numeric_id(p)) {
            return Err(UpdateError::InvalidRelease(format!("非法版本号: {raw}")));
        }
        let parse_num = |s: &str| {
            s.parse::<u64>()
                .map_err(|_| UpdateError::InvalidRelease(format!("非法版本号: {raw}")))
        };
        let mut pre_ids = Vec::new();
        if !pre.is_empty() {
            for part in pre.split('.') {
                if is_numeric_id(part) {
                    pre_ids.push(PreId::Num(parse_num(part)?));
                } else if !part.is_empty()
                    && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    pre_ids.push(PreId::Alpha(part.to_ascii_lowercase()));
                } else {
                    return Err(UpdateError::InvalidRelease(format!(
                        "非法预发布标识: {raw}"
                    )));
                }
            }
        }
        Ok(Self {
            major: parse_num(nums[0])?,
            minor: parse_num(nums[1])?,
            patch: parse_num(nums[2])?,
            pre: pre_ids,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

fn is_numeric_id(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}

impl Ord for SemVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(other.pre.iter()) {
                        let ord = match (a, b) {
                            (PreId::Num(x), PreId::Num(y)) => x.cmp(y),
                            (PreId::Num(_), PreId::Alpha(_)) => Ordering::Less,
                            (PreId::Alpha(_), PreId::Num(_)) => Ordering::Greater,
                            (PreId::Alpha(x), PreId::Alpha(y)) => x.cmp(y),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for SemVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: SemVersion,
    pub name: String,
    pub notes: String,
    pub url: String,
    pub prerelease: bool,
    pub package: Option<ReleaseAsset>,
    pub sums: Option<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    body: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn is_linux_package(name: &str) -> bool {
    name.starts_with("sofadec-") && name.ends_with("-linux-x86_64.tar.gz")
}

pub fn parse_latest_release(json: &str) -> Result<ReleaseInfo, UpdateError> {
    let raw: GhRelease = serde_json::from_str(json)
        .map_err(|e| UpdateError::InvalidRelease(format!("JSON 解析失败: {e}")))?;
    if raw.draft {
        return Err(UpdateError::InvalidRelease("草稿发布不可见".into()));
    }
    let version = SemVersion::parse(&raw.tag_name)?;
    if version.is_prerelease() && !raw.prerelease {
        return Err(UpdateError::InvalidRelease(
            "预发布版本号与 GitHub prerelease 标记不一致".into(),
        ));
    }
    if !raw
        .html_url
        .starts_with("https://github.com/GitHubNull/SofaDeck/releases/")
    {
        return Err(UpdateError::InvalidRelease("非预期的发布页地址".into()));
    }
    let mut package = None;
    let mut sums = None;
    for asset in raw.assets {
        if !asset.browser_download_url.starts_with("https://") {
            continue;
        }
        let entry = ReleaseAsset {
            name: asset.name,
            url: asset.browser_download_url,
            size: asset.size,
        };
        if is_linux_package(&entry.name) {
            package = Some(entry);
        } else if entry.name == SHA256SUMS_FILE {
            sums = Some(entry);
        }
    }
    Ok(ReleaseInfo {
        tag: raw.tag_name,
        version,
        name: raw.name,
        notes: raw.body,
        url: raw.html_url,
        prerelease: raw.prerelease,
        package,
        sums,
    })
}

pub fn is_update_available(current: &str, latest: &ReleaseInfo) -> bool {
    SemVersion::parse(current).is_ok_and(|cur| latest.version > cur)
}

pub fn should_auto_check(auto_check: bool, last_checked_at: Option<u64>, now_unix: u64) -> bool {
    auto_check
        && last_checked_at
            .is_none_or(|last| now_unix < last || now_unix - last >= AUTO_CHECK_INTERVAL_SECS)
}

pub fn default_updates_dir() -> PathBuf {
    ProjectDirs::from("io", "sofadec", "sofadec")
        .map(|dirs| dirs.data_dir().join("updates"))
        .unwrap_or_else(|| PathBuf::from("updates"))
}

/// Extracts the pinned SHA-256 for `file_name` from a `SHA256SUMS` file.
pub fn expected_sha256_from_sums(sums: &str, file_name: &str) -> Result<String, UpdateError> {
    for line in sums.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let name = name.trim_start_matches('*');
        if name == file_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    Err(UpdateError::Checksum(format!(
        "SHA256SUMS 中未找到 {file_name}"
    )))
}

pub trait UpdateFetcher {
    fn get_text(&mut self, url: &str, max_bytes: u64) -> Result<String, UpdateError>;
    fn download(
        &mut self,
        url: &str,
        dest_part: &Path,
        cancel: &AtomicBool,
        on_bytes: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), UpdateError>;
}

#[derive(Debug)]
pub struct UreqUpdateFetcher {
    agent: ureq::Agent,
}

/// Builds a NativeTls agent honoring the supplied environment proxy.
/// `ureq 3.6` defaults `TlsProvider` to Rustls unless overridden explicitly.
pub fn build_github_agent(proxy: Option<ureq::Proxy>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .proxy(proxy)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .new_agent()
}

impl UreqUpdateFetcher {
    pub fn new(agent: ureq::Agent) -> Self {
        Self { agent }
    }
}

impl Default for UreqUpdateFetcher {
    fn default() -> Self {
        Self::new(build_github_agent(ureq::Proxy::try_from_env()))
    }
}

impl UpdateFetcher for UreqUpdateFetcher {
    fn get_text(&mut self, url: &str, max_bytes: u64) -> Result<String, UpdateError> {
        let mut resp = self
            .agent
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| UpdateError::Network(format!("{url}: {e}")))?;
        if let Some(err) = response_error(&resp, url) {
            return Err(err);
        }
        resp.body_mut()
            .with_config()
            .limit(max_bytes)
            .read_to_string()
            .map_err(|e| UpdateError::Network(format!("{url}: {e}")))
    }

    fn download(
        &mut self,
        url: &str,
        dest_part: &Path,
        cancel: &AtomicBool,
        on_bytes: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), UpdateError> {
        let mut resp = self
            .agent
            .get(url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| UpdateError::Network(format!("{url}: {e}")))?;
        if let Some(err) = response_error(&resp, url) {
            return Err(err);
        }
        let total = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let mut reader = resp.body_mut().as_reader();
        let mut file = fs::File::create(dest_part).map_err(|e| UpdateError::Io(e.to_string()))?;
        let mut downloaded = 0u64;
        let mut buf = [0u8; 128 * 1024];
        loop {
            if cancel.load(AtomicOrdering::Relaxed) {
                return Err(UpdateError::Cancelled);
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| UpdateError::Network(format!("{url}: {e}")))?;
            if n == 0 {
                break;
            }
            std::io::Write::write_all(&mut file, &buf[..n])
                .map_err(|e| UpdateError::Io(e.to_string()))?;
            downloaded += n as u64;
            on_bytes(downloaded, total);
        }
        std::io::Write::flush(&mut file).map_err(|e| UpdateError::Io(e.to_string()))
    }
}

fn response_error(resp: &ureq::http::Response<ureq::Body>, url: &str) -> Option<UpdateError> {
    let remaining = resp
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok());
    http_status_error(resp.status().as_u16(), remaining, url)
}

pub fn fetch_latest_release(fetcher: &mut dyn UpdateFetcher) -> Result<ReleaseInfo, UpdateError> {
    let json = fetcher.get_text(RELEASES_API_URL, MAX_RELEASE_JSON_BYTES)?;
    parse_latest_release(&json)
}

/// Downloads `SHA256SUMS` and the Linux tarball into `dest_dir/<version>/`,
/// verifying the tarball's SHA-256 before atomically renaming `.part`.
pub fn download_release_package(
    fetcher: &mut dyn UpdateFetcher,
    release: &ReleaseInfo,
    base_dir: &Path,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64, Option<u64>),
) -> Result<PathBuf, UpdateError> {
    let pkg = release.package.as_ref().ok_or(UpdateError::NoPackage)?;
    let sums_asset = release
        .sums
        .as_ref()
        .ok_or_else(|| UpdateError::Checksum("发布缺少 SHA256SUMS，拒绝下载未校验安装包".into()))?;
    if cancel.load(AtomicOrdering::Relaxed) {
        return Err(UpdateError::Cancelled);
    }
    let sums = fetcher.get_text(&sums_asset.url, 64 * 1024)?;
    let expected = expected_sha256_from_sums(&sums, &pkg.name)?;

    let dir = base_dir.join(release.version.to_string());
    fs::create_dir_all(&dir).map_err(|e| UpdateError::Io(e.to_string()))?;
    let target = dir.join(&pkg.name);
    if target.is_file() && sha256_file(&target)? == expected {
        return Ok(target);
    }
    let part = dir.join(format!("{}.part", pkg.name));
    let result = fetcher.download(&pkg.url, &part, cancel, on_bytes);
    if let Err(err) = result {
        let _ = fs::remove_file(&part);
        return Err(err);
    }
    let actual = sha256_file(&part)?;
    if actual != expected {
        let _ = fs::remove_file(&part);
        return Err(UpdateError::Checksum(pkg.name.clone()));
    }
    fs::rename(&part, &target).map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(target)
}

fn sha256_file(path: &Path) -> Result<String, UpdateError> {
    let mut file = fs::File::open(path).map_err(|e| UpdateError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 256 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| UpdateError::Io(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

impl std::fmt::Display for SemVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-")?;
            for (i, id) in self.pre.iter().enumerate() {
                if i > 0 {
                    write!(f, ".")?;
                }
                match id {
                    PreId::Num(n) => write!(f, "{n}")?,
                    PreId::Alpha(s) => write!(f, "{s}")?,
                }
            }
        }
        Ok(())
    }
}
