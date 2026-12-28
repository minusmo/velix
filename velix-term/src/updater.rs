use std::cmp::Ordering;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::config::{default_cache_dir, UpdateConfig};

pub const GITHUB_REPO: &str = "minusmo/velix";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API_URL: &str = "https://api.github.com/repos/minusmo/velix/releases?per_page=20";
pub const REPO_GIT_URL: &str = "https://github.com/minusmo/velix";

/// SemVer 2.0.0 identifier inside a pre-release section (e.g. `alpha`, `13`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreId {
    Numeric(u64),
    AlphaNumeric(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNumeric(_)) => Ordering::Less,
            (Self::AlphaNumeric(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNumeric(a), Self::AlphaNumeric(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Minimal, zero-dependency SemVer 2.0.0 version parser and comparator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PreId>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let no_v = trimmed.strip_prefix('v').unwrap_or(trimmed);
        // Strip optional `+build` metadata per SemVer 2.0.0
        let without_build = no_v.split('+').next()?;
        let (core, pre_str) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };
        let mut nums = core.split('.');
        let major = nums.next()?.parse::<u64>().ok()?;
        let minor = nums.next()?.parse::<u64>().ok()?;
        let patch = nums.next()?.parse::<u64>().ok()?;
        if nums.next().is_some() {
            return None;
        }
        let mut pre = Vec::new();
        if let Some(p) = pre_str {
            if p.is_empty() {
                return None;
            }
            for part in p.split('.') {
                if part.is_empty() {
                    return None;
                }
                if part.chars().all(|c| c.is_ascii_digit()) {
                    pre.push(PreId::Numeric(part.parse::<u64>().ok()?));
                } else {
                    pre.push(PreId::AlphaNumeric(part.to_string()));
                }
            }
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A normal release has higher precedence than a pre-release.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-")?;
            for (i, id) in self.pre.iter().enumerate() {
                if i > 0 {
                    write!(f, ".")?;
                }
                match id {
                    PreId::Numeric(n) => write!(f, "{n}")?,
                    PreId::AlphaNumeric(s) => write!(f, "{s}")?,
                }
            }
        }
        Ok(())
    }
}

pub fn current_version() -> SemVer {
    SemVer::parse(CURRENT_VERSION).unwrap_or(SemVer {
        major: 0,
        minor: 0,
        patch: 0,
        pre: Vec::new(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: SemVer,
    pub prerelease: bool,
    pub html_url: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate {
        current: SemVer,
        latest: Option<ReleaseInfo>,
    },
    UpdateAvailable {
        current: SemVer,
        latest: ReleaseInfo,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallMethod {
    PrebuiltBinary {
        target: String,
        binary_path: PathBuf,
    },
    CargoInstall {
        fallback_reason: Option<String>,
    },
}

impl InstallMethod {
    pub fn short_label(&self) -> &'static str {
        match self {
            Self::PrebuiltBinary { .. } => "prebuilt binary",
            Self::CargoInstall { .. } => "cargo install",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReport {
    pub tag: String,
    pub method: InstallMethod,
}

/// Async events sent from background update tasks to the TUI event loop.
#[derive(Debug, Clone)]
pub enum UpdateEvent {
    CheckFinished {
        manual: bool,
        install_if_available: bool,
        force: bool,
        result: std::result::Result<CheckOutcome, String>,
    },
    InstallFinished {
        target_tag: String,
        automatic: bool,
        result: std::result::Result<InstallReport, String>,
    },
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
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
}

/// Parse GitHub Releases API JSON and return the highest valid `SemVer` release.
pub fn parse_releases_json(json: &str, include_prerelease: bool) -> Result<Option<ReleaseInfo>> {
    let releases: Vec<GhRelease> =
        serde_json::from_str(json).context("invalid GitHub Releases JSON")?;
    let mut best: Option<ReleaseInfo> = None;

    for rel in releases {
        if rel.draft {
            continue;
        }
        let Some(version) = SemVer::parse(&rel.tag_name) else {
            continue;
        };
        let is_pre = rel.prerelease || version.is_prerelease();
        if is_pre && !include_prerelease {
            continue;
        }
        let info = ReleaseInfo {
            tag_name: rel.tag_name.clone(),
            version,
            prerelease: is_pre,
            html_url: if rel.html_url.is_empty() {
                format!("{REPO_GIT_URL}/releases/tag/{}", rel.tag_name)
            } else {
                rel.html_url
            },
            assets: rel
                .assets
                .into_iter()
                .map(|a| ReleaseAsset {
                    name: a.name,
                    download_url: a.browser_download_url,
                })
                .collect(),
        };
        if best.as_ref().map_or(true, |b| info.version > b.version) {
            best = Some(info);
        }
    }

    Ok(best)
}

/// Parse `git ls-remote --tags --refs` output as a rate-limit/offline-API fallback.
pub fn parse_git_ls_remote_tags(output: &str, include_prerelease: bool) -> Option<ReleaseInfo> {
    let mut best: Option<ReleaseInfo> = None;
    for line in output.lines() {
        let Some((_, ref_name)) = line.split_once('\t') else {
            continue;
        };
        let Some(raw_tag) = ref_name.strip_prefix("refs/tags/") else {
            continue;
        };
        let tag = raw_tag.strip_suffix("^{}").unwrap_or(raw_tag);
        let Some(version) = SemVer::parse(tag) else {
            continue;
        };
        let is_pre = version.is_prerelease();
        if is_pre && !include_prerelease {
            continue;
        }
        let info = ReleaseInfo {
            tag_name: tag.to_string(),
            version,
            prerelease: is_pre,
            html_url: format!("{REPO_GIT_URL}/releases/tag/{tag}"),
            assets: Vec::new(),
        };
        if best.as_ref().map_or(true, |b| info.version > b.version) {
            best = Some(info);
        }
    }
    best
}

/// Returns the Rust target triple for prebuilt release assets on this host.
pub fn current_target_triple() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("x86_64-apple-darwin")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("x86_64-unknown-linux-gnu")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("aarch64-unknown-linux-gnu")
    } else {
        None
    }
}

/// Find the prebuilt `.tar.gz` archive matching `target` inside a release's assets.
pub fn find_binary_asset<'a>(release: &'a ReleaseInfo, target: &str) -> Option<&'a ReleaseAsset> {
    let exact = format!("velix-{}-{target}.tar.gz", release.tag_name);
    release
        .assets
        .iter()
        .find(|a| a.name == exact)
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|a| a.name.contains(target) && a.name.ends_with(".tar.gz"))
        })
}

/// Find the `SHA256SUMS.txt` asset in a release, if published.
pub fn find_checksum_asset(release: &ReleaseInfo) -> Option<&ReleaseAsset> {
    release.assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        lower == "sha256sums.txt" || lower == "sha256sums"
    })
}

/// Extract the expected lowercase hex SHA-256 digest for `filename` from a `SHA256SUMS.txt` body.
pub fn parse_sha256_for_file(checksums_text: &str, filename: &str) -> Option<String> {
    for line in checksums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?;
        let clean_name = name.trim_start_matches('*').trim_start_matches("./");
        if clean_name == filename && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateCheckCache {
    pub last_checked_unix: u64,
    #[serde(default)]
    pub latest_tag: Option<String>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

impl UpdateCheckCache {
    pub fn load(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let body = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn is_due(&self, now_unix: u64, interval_hours: u64) -> bool {
        if interval_hours == 0 {
            return true;
        }
        let interval_secs = interval_hours.saturating_mul(3600);
        now_unix.saturating_sub(self.last_checked_unix) >= interval_secs
    }

    pub fn to_release_info(&self, include_prerelease: bool) -> Option<ReleaseInfo> {
        let tag = self.latest_tag.as_ref()?;
        let version = SemVer::parse(tag)?;
        let is_pre = self.prerelease || version.is_prerelease();
        if is_pre && !include_prerelease {
            return None;
        }
        Some(ReleaseInfo {
            tag_name: tag.clone(),
            version,
            prerelease: is_pre,
            html_url: self
                .html_url
                .clone()
                .unwrap_or_else(|| format!("{REPO_GIT_URL}/releases/tag/{tag}")),
            assets: self.assets.clone(),
        })
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn default_cache_file() -> Option<PathBuf> {
    default_cache_dir().map(|d| d.join("update-check.json"))
}

/// Returns true if the user disabled background update checks via environment variable.
pub fn env_disables_update_check() -> bool {
    matches!(
        std::env::var("VELIX_NO_UPDATE_CHECK")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

/// Fetch the latest matching release from GitHub Releases API, falling back to `git ls-remote`.
pub async fn fetch_latest_release(include_prerelease: bool) -> Result<Option<ReleaseInfo>> {
    let user_agent = format!("velix/{CURRENT_VERSION}");
    let curl_out = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "8",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {user_agent}"),
            RELEASES_API_URL,
        ])
        .output()
        .await;

    let api_err = match curl_out {
        Ok(out) if out.status.success() => {
            let body = String::from_utf8_lossy(&out.stdout);
            match parse_releases_json(&body, include_prerelease) {
                Ok(rel) => return Ok(rel),
                Err(e) => format!("failed to parse GitHub Releases API response: {e}"),
            }
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            format!(
                "curl failed ({}): {}",
                out.status,
                if stderr.is_empty() {
                    "network error".to_string()
                } else {
                    stderr
                }
            )
        }
        Err(e) => format!("curl unavailable: {e}"),
    };

    // Fallback: `git ls-remote --tags --refs` works even without GitHub API quota
    let git_out = Command::new("git")
        .args(["ls-remote", "--tags", "--refs", REPO_GIT_URL])
        .output()
        .await;
    match git_out {
        Ok(out) if out.status.success() => {
            let body = String::from_utf8_lossy(&out.stdout);
            Ok(parse_git_ls_remote_tags(&body, include_prerelease))
        }
        _ => Err(anyhow!("{api_err}")),
    }
}

/// Check if a newer release is available, honoring `UpdateConfig::check_interval_hours`
/// unless `bypass_cache` is true (e.g. manual `:selfupdate` or `velix --check-update`).
pub async fn check_for_update(
    config: &UpdateConfig,
    bypass_cache: bool,
) -> Result<CheckOutcome> {
    let current = current_version();
    let cache_path = default_cache_file();
    let now = now_unix_secs();

    if !bypass_cache {
        if let Some(ref path) = cache_path {
            if let Some(cache) = UpdateCheckCache::load(path) {
                if !cache.is_due(now, config.check_interval_hours) {
                    if let Some(cached_rel) = cache.to_release_info(config.include_prerelease) {
                        if cached_rel.version > current {
                            return Ok(CheckOutcome::UpdateAvailable {
                                current,
                                latest: cached_rel,
                            });
                        }
                        return Ok(CheckOutcome::UpToDate {
                            current,
                            latest: Some(cached_rel),
                        });
                    }
                    return Ok(CheckOutcome::UpToDate {
                        current,
                        latest: None,
                    });
                }
            }
        }
    }

    let latest = fetch_latest_release(config.include_prerelease).await?;

    if let Some(ref path) = cache_path {
        let cache = UpdateCheckCache {
            last_checked_unix: now,
            latest_tag: latest.as_ref().map(|r| r.tag_name.clone()),
            html_url: latest.as_ref().map(|r| r.html_url.clone()),
            prerelease: latest.as_ref().map_or(false, |r| r.prerelease),
            assets: latest.as_ref().map_or_else(Vec::new, |r| r.assets.clone()),
        };
        let _ = cache.save(path);
    }

    match latest {
        Some(rel) if rel.version > current => Ok(CheckOutcome::UpdateAvailable {
            current,
            latest: rel,
        }),
        other => Ok(CheckOutcome::UpToDate {
            current,
            latest: other,
        }),
    }
}

/// Locate the extracted `velix` binary inside `dir` (either `<dir>/velix` or `<dir>/*/velix`).
pub fn find_extracted_binary(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("velix");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let nested = path.join("velix");
            if nested.is_file() {
                return Some(nested);
            }
        }
    }
    None
}

/// Atomically replace `target_exe` with `new_binary` by staging on the same filesystem and renaming.
pub fn replace_executable(target_exe: &Path, new_binary: &Path) -> Result<PathBuf> {
    let resolved = fs::canonicalize(target_exe).unwrap_or_else(|_| target_exe.to_path_buf());
    let parent = resolved
        .parent()
        .ok_or_else(|| anyhow!("cannot resolve parent directory of {}", resolved.display()))?;
    let file_name = resolved
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("velix");
    let staged = parent.join(format!(".{file_name}.new.{}", std::process::id()));

    fs::copy(new_binary, &staged).with_context(|| {
        format!(
            "failed to stage updated binary at {} (check write permissions)",
            staged.display()
        )
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&staged, perms)?;
    }

    if let Err(e) = fs::rename(&staged, &resolved) {
        let _ = fs::remove_file(&staged);
        return Err(e).with_context(|| {
            format!(
                "failed to replace executable at {}",
                resolved.display()
            )
        });
    }

    Ok(resolved)
}

async fn compute_file_sha256(path: &Path) -> Result<String> {
    // Try `sha256sum` (Linux) first, then `shasum -a 256` (macOS).
    let path_str = path
        .to_str()
        .ok_or_else(|| anyhow!("non-UTF-8 temp path"))?;

    if let Ok(out) = Command::new("sha256sum").arg(path_str).output().await {
        if out.status.success() {
            if let Some(hash) = String::from_utf8_lossy(&out.stdout).split_whitespace().next() {
                if hash.len() == 64 {
                    return Ok(hash.to_ascii_lowercase());
                }
            }
        }
    }
    if let Ok(out) = Command::new("shasum")
        .args(["-a", "256", path_str])
        .output()
        .await
    {
        if out.status.success() {
            if let Some(hash) = String::from_utf8_lossy(&out.stdout).split_whitespace().next() {
                if hash.len() == 64 {
                    return Ok(hash.to_ascii_lowercase());
                }
            }
        }
    }
    bail!("neither sha256sum nor shasum is available to verify checksum")
}

/// Error type distinguishing security/checksum aborts from fallback-eligible errors.
enum BinaryInstallError {
    /// Checksum mismatch — MUST abort immediately without falling back.
    ChecksumMismatch(String),
    /// Download/platform/permission issue — safe to fall back to `cargo install`.
    FallbackEligible(String),
}

async fn try_install_prebuilt_binary(
    release: &ReleaseInfo,
    target_exe: &Path,
) -> std::result::Result<InstallReport, BinaryInstallError> {
    let target = current_target_triple().ok_or_else(|| {
        BinaryInstallError::FallbackEligible("unsupported prebuilt binary platform".into())
    })?;
    let asset = find_binary_asset(release, target).ok_or_else(|| {
        BinaryInstallError::FallbackEligible(format!(
            "no prebuilt binary asset for {target} in {}",
            release.tag_name
        ))
    })?;

    let work_dir = std::env::temp_dir().join(format!(
        "velix-update-{}-{}",
        std::process::id(),
        now_unix_secs()
    ));
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir)
        .map_err(|e| BinaryInstallError::FallbackEligible(format!("temp dir error: {e}")))?;

    let result = async {
        let archive_path = work_dir.join(&asset.name);
        let user_agent = format!("velix/{CURRENT_VERSION}");
        let dl = Command::new("curl")
            .args([
                "-fsSL",
                "--retry",
                "2",
                "--connect-timeout",
                "15",
                "--max-time",
                "120",
                "-H",
                &format!("User-Agent: {user_agent}"),
                "-o",
            ])
            .arg(&archive_path)
            .arg(&asset.download_url)
            .output()
            .await
            .map_err(|e| BinaryInstallError::FallbackEligible(format!("curl failed: {e}")))?;

        if !dl.status.success() {
            let err = String::from_utf8_lossy(&dl.stderr).trim().to_string();
            return Err(BinaryInstallError::FallbackEligible(format!(
                "download failed: {err}"
            )));
        }

        // Verify SHA-256 if SHA256SUMS.txt is published alongside the release
        if let Some(checksum_asset) = find_checksum_asset(release) {
            let sums_out = Command::new("curl")
                .args([
                    "-fsSL",
                    "--connect-timeout",
                    "10",
                    "--max-time",
                    "30",
                    "-H",
                    &format!("User-Agent: {user_agent}"),
                ])
                .arg(&checksum_asset.download_url)
                .output()
                .await;
            if let Ok(out) = sums_out {
                if out.status.success() {
                    let sums_text = String::from_utf8_lossy(&out.stdout);
                    if let Some(expected) = parse_sha256_for_file(&sums_text, &asset.name) {
                        match compute_file_sha256(&archive_path).await {
                            Ok(actual) if actual != expected => {
                                return Err(BinaryInstallError::ChecksumMismatch(format!(
                                    "SHA-256 mismatch for {}: expected {expected}, got {actual}",
                                    asset.name
                                )));
                            }
                            Ok(_) => {}
                            Err(e) => {
                                return Err(BinaryInstallError::FallbackEligible(e.to_string()));
                            }
                        }
                    }
                }
            }
        }

        let extract_dir = work_dir.join("extract");
        fs::create_dir_all(&extract_dir)
            .map_err(|e| BinaryInstallError::FallbackEligible(format!("extract dir error: {e}")))?;
        let tar_out = Command::new("tar")
            .arg("-xzf")
            .arg(&archive_path)
            .arg("-C")
            .arg(&extract_dir)
            .output()
            .await
            .map_err(|e| BinaryInstallError::FallbackEligible(format!("tar failed: {e}")))?;
        if !tar_out.status.success() {
            let err = String::from_utf8_lossy(&tar_out.stderr).trim().to_string();
            return Err(BinaryInstallError::FallbackEligible(format!(
                "tar extraction failed: {err}"
            )));
        }

        let new_bin = find_extracted_binary(&extract_dir).ok_or_else(|| {
            BinaryInstallError::FallbackEligible(
                "downloaded archive did not contain a `velix` binary".into(),
            )
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&new_bin, fs::Permissions::from_mode(0o755));
        }

        // Verify the downloaded binary executes cleanly on this machine (guards glibc/arch mismatch)
        let probe = Command::new(&new_bin).arg("--version").output().await;
        match probe {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(BinaryInstallError::FallbackEligible(format!(
                    "prebuilt binary failed self-check: {err}"
                )));
            }
            Err(e) => {
                return Err(BinaryInstallError::FallbackEligible(format!(
                    "prebuilt binary could not execute: {e}"
                )));
            }
        }

        let installed_path = replace_executable(target_exe, &new_bin)
            .map_err(|e| BinaryInstallError::FallbackEligible(e.to_string()))?;

        Ok(InstallReport {
            tag: release.tag_name.clone(),
            method: InstallMethod::PrebuiltBinary {
                target: target.to_string(),
                binary_path: installed_path,
            },
        })
    }
    .await;

    let _ = fs::remove_dir_all(&work_dir);
    result
}

async fn install_via_cargo(tag: &str, fallback_reason: Option<String>) -> Result<InstallReport> {
    let out = Command::new("cargo")
        .args([
            "install",
            "--locked",
            "--force",
            "--git",
            REPO_GIT_URL,
            "--tag",
            tag,
            "velix-term",
        ])
        .output()
        .await
        .context("failed to run `cargo install` (is Rust/cargo installed on PATH?)")?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("unknown error")
            .trim();
        bail!("cargo install failed ({}): {tail}", out.status);
    }

    Ok(InstallReport {
        tag: tag.to_string(),
        method: InstallMethod::CargoInstall { fallback_reason },
    })
}

/// Install `release`: tries the prebuilt GitHub Release binary first (with SHA-256 verification
/// and atomic executable replacement), falling back to `cargo install --locked --git ... --tag`.
pub async fn install_release(release: &ReleaseInfo) -> Result<InstallReport> {
    let fallback_reason = match std::env::current_exe() {
        Ok(exe) => match try_install_prebuilt_binary(release, &exe).await {
            Ok(report) => return Ok(report),
            Err(BinaryInstallError::ChecksumMismatch(msg)) => bail!("{msg}"),
            Err(BinaryInstallError::FallbackEligible(reason)) => Some(reason),
        },
        Err(e) => Some(format!("could not determine current executable path: {e}")),
    };

    install_via_cargo(&release.tag_name, fallback_reason).await
}

/// CLI handler for `velix --check-update`.
pub async fn run_cli_check_update(config: &UpdateConfig) -> Result<()> {
    println!("Checking for Velix updates (current: v{CURRENT_VERSION})...");
    match check_for_update(config, true).await? {
        CheckOutcome::UpdateAvailable { current, latest } => {
            println!("Update available: {} (current: v{current})", latest.tag_name);
            println!("Release notes: {}", latest.html_url);
            if let Some(target) = current_target_triple() {
                if find_binary_asset(&latest, target).is_some() {
                    println!("Install method: prebuilt binary ({target})");
                } else {
                    println!("Install method: cargo install (no prebuilt binary for {target} yet)");
                }
            }
            println!("Run `velix --update` (or `:selfupdate` inside Velix) to install.");
        }
        CheckOutcome::UpToDate { current, latest } => {
            if let Some(rel) = latest {
                println!("Velix is up to date (v{current}, latest: {}).", rel.tag_name);
            } else {
                println!("Velix is up to date (v{current}).");
            }
        }
    }
    Ok(())
}

/// CLI handler for `velix --update [--force]`.
pub async fn run_cli_update(config: &UpdateConfig, force: bool) -> Result<()> {
    println!("Checking for Velix updates (current: v{CURRENT_VERSION})...");
    let outcome = check_for_update(config, true).await?;
    let target_release = match outcome {
        CheckOutcome::UpdateAvailable { current, latest } => {
            println!("New release found: {} (current: v{current})", latest.tag_name);
            latest
        }
        CheckOutcome::UpToDate { current, latest } => {
            if !force {
                println!("Velix is already up to date (v{current}). Pass --force to reinstall.");
                return Ok(());
            }
            match latest {
                Some(rel) => {
                    println!(
                        "Forcing reinstall of {} (current: v{current})...",
                        rel.tag_name
                    );
                    rel
                }
                None => bail!("no matching release found on GitHub ({GITHUB_REPO})"),
            }
        }
    };

    if let Some(target) = current_target_triple() {
        if find_binary_asset(&target_release, target).is_some() {
            println!("Downloading prebuilt binary for {target}...");
        } else {
            println!("No prebuilt binary for {target}; building via `cargo install`...");
        }
    } else {
        println!("Installing via `cargo install`...");
    }

    let report = install_release(&target_release).await?;
    match &report.method {
        InstallMethod::PrebuiltBinary {
            target,
            binary_path,
        } => {
            println!(
                "Successfully updated velix to {} via prebuilt binary ({target}) at {}.",
                report.tag,
                binary_path.display()
            );
        }
        InstallMethod::CargoInstall { fallback_reason } => {
            if let Some(reason) = fallback_reason {
                println!("(Prebuilt binary skipped: {reason})");
            }
            println!(
                "Successfully updated velix to {} via `cargo install`.",
                report.tag
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parses_and_orders_prereleases_correctly() {
        let versions = [
            "v0.1.0-alpha.2",
            "v0.1.0-alpha.9",
            "v0.1.0-alpha.10",
            "v0.1.0-alpha.13",
            "v0.1.0-beta.1",
            "v0.1.0-rc.1",
            "v0.1.0",
            "v0.1.1",
            "0.2.0-alpha.1+build.5",
            "0.2.0",
        ];
        let parsed: Vec<SemVer> = versions
            .iter()
            .map(|v| SemVer::parse(v).unwrap_or_else(|| panic!("failed to parse {v}")))
            .collect();
        for pair in parsed.windows(2) {
            assert!(
                pair[0] < pair[1],
                "expected {} < {}",
                pair[0],
                pair[1]
            );
        }
        assert!(parsed[0].is_prerelease());
        assert!(!SemVer::parse("v0.1.0").unwrap().is_prerelease());
        assert!(SemVer::parse("not-a-version").is_none());
        assert!(SemVer::parse("v0.1").is_none());
    }

    #[test]
    fn parse_releases_json_selects_highest_respecting_prerelease_flag() {
        let json = r#"[
            {
                "tag_name": "v0.1.0-alpha.9",
                "html_url": "https://github.com/minusmo/velix/releases/tag/v0.1.0-alpha.9",
                "draft": false,
                "prerelease": true,
                "assets": []
            },
            {
                "tag_name": "v0.1.0-alpha.14",
                "html_url": "https://github.com/minusmo/velix/releases/tag/v0.1.0-alpha.14",
                "draft": false,
                "prerelease": true,
                "assets": [
                    {
                        "name": "velix-v0.1.0-alpha.14-aarch64-apple-darwin.tar.gz",
                        "browser_download_url": "https://example.com/mac-arm64.tar.gz"
                    },
                    {
                        "name": "SHA256SUMS.txt",
                        "browser_download_url": "https://example.com/SHA256SUMS.txt"
                    }
                ]
            },
            {
                "tag_name": "v9.9.9",
                "html_url": "https://example.com/draft",
                "draft": true,
                "prerelease": false,
                "assets": []
            },
            {
                "tag_name": "v0.0.9",
                "html_url": "https://github.com/minusmo/velix/releases/tag/v0.0.9",
                "draft": false,
                "prerelease": false,
                "assets": []
            }
        ]"#;

        let with_pre = parse_releases_json(json, true).unwrap().unwrap();
        assert_eq!(with_pre.tag_name, "v0.1.0-alpha.14");
        assert!(with_pre.prerelease);
        assert_eq!(with_pre.assets.len(), 2);

        let stable_only = parse_releases_json(json, false).unwrap().unwrap();
        assert_eq!(stable_only.tag_name, "v0.0.9");
        assert!(!stable_only.prerelease);
    }

    #[test]
    fn parse_git_ls_remote_tags_handles_peeled_tags_and_prerelease_filter() {
        let output = "\
aaaa\trefs/tags/v0.1.0-alpha.9
bbbb\trefs/tags/v0.1.0-alpha.14
cccc\trefs/tags/v0.1.0-alpha.14^{}
dddd\trefs/tags/not-semver
eeee\trefs/tags/v0.0.8
";
        let with_pre = parse_git_ls_remote_tags(output, true).unwrap();
        assert_eq!(with_pre.tag_name, "v0.1.0-alpha.14");

        let stable = parse_git_ls_remote_tags(output, false).unwrap();
        assert_eq!(stable.tag_name, "v0.0.8");
    }

    #[test]
    fn matches_platform_asset_and_parses_sha256sums() {
        let release = ReleaseInfo {
            tag_name: "v0.1.0-alpha.14".into(),
            version: SemVer::parse("v0.1.0-alpha.14").unwrap(),
            prerelease: true,
            html_url: "https://example.com".into(),
            assets: vec![
                ReleaseAsset {
                    name: "velix-v0.1.0-alpha.14-x86_64-unknown-linux-gnu.tar.gz".into(),
                    download_url: "https://example.com/linux-x64.tar.gz".into(),
                },
                ReleaseAsset {
                    name: "velix-v0.1.0-alpha.14-aarch64-apple-darwin.tar.gz".into(),
                    download_url: "https://example.com/mac-arm64.tar.gz".into(),
                },
                ReleaseAsset {
                    name: "SHA256SUMS.txt".into(),
                    download_url: "https://example.com/SHA256SUMS.txt".into(),
                },
            ],
        };

        let mac = find_binary_asset(&release, "aarch64-apple-darwin").unwrap();
        assert_eq!(mac.download_url, "https://example.com/mac-arm64.tar.gz");
        assert!(find_binary_asset(&release, "riscv64-unknown-linux-gnu").is_none());
        assert_eq!(find_checksum_asset(&release).unwrap().name, "SHA256SUMS.txt");

        let sums = "\
# Velix release checksums
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  velix-v0.1.0-alpha.14-aarch64-apple-darwin.tar.gz
fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 *./velix-v0.1.0-alpha.14-x86_64-unknown-linux-gnu.tar.gz
";
        assert_eq!(
            parse_sha256_for_file(sums, "velix-v0.1.0-alpha.14-aarch64-apple-darwin.tar.gz")
                .as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            parse_sha256_for_file(sums, "velix-v0.1.0-alpha.14-x86_64-unknown-linux-gnu.tar.gz")
                .as_deref(),
            Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
        );
        assert!(parse_sha256_for_file(sums, "missing.tar.gz").is_none());
    }

    #[test]
    fn update_check_cache_throttles_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!("velix-upd-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("update-check.json");

        let cache = UpdateCheckCache {
            last_checked_unix: 10_000,
            latest_tag: Some("v0.2.0".into()),
            html_url: Some("https://example.com/v0.2.0".into()),
            prerelease: false,
            assets: Vec::new(),
        };
        cache.save(&path).unwrap();
        let loaded = UpdateCheckCache::load(&path).unwrap();
        assert_eq!(loaded, cache);

        // Within 6h interval -> not due; past 6h -> due; interval 0 -> always due
        assert!(!loaded.is_due(10_000 + 3600, 6));
        assert!(loaded.is_due(10_000 + 6 * 3600, 6));
        assert!(loaded.is_due(10_000, 0));

        let rel = loaded.to_release_info(false).unwrap();
        assert_eq!(rel.tag_name, "v0.2.0");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_executable_atomically_swaps_binary_and_finds_extracted() {
        let dir = std::env::temp_dir().join(format!("velix-upd-swap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let bin_dir = dir.join("bin");
        let extract_dir = dir.join("extract").join("velix-v0.1.0-alpha.14");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&extract_dir).unwrap();

        let current_bin = bin_dir.join("velix");
        fs::write(&current_bin, b"old-binary").unwrap();
        let extracted_bin = extract_dir.join("velix");
        fs::write(&extracted_bin, b"new-binary").unwrap();

        let found = find_extracted_binary(&dir.join("extract")).unwrap();
        assert_eq!(found, extracted_bin);

        let replaced = replace_executable(&current_bin, &found).unwrap();
        assert_eq!(fs::read(&replaced).unwrap(), b"new-binary");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&replaced).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
