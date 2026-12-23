//! Secure update discovery, verification and preparation.
//!
//! Security model:
//! * release metadata comes from the official GitHub Releases API (no token);
//! * the authoritative artifact description is an Ed25519-signed manifest
//!   embedded in the release as `*-update.json`;
//! * the application embeds only the trusted public key; a missing, malformed
//!   or invalid signature fails closed (no checksum-only fallback);
//! * downloads are staged under the per-user config directory, restricted to
//!   GitHub release URLs, verified by size and SHA-256 before installation.
use anyhow::{bail, ensure, Context, Result};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const REPO: &str = "toxxxaka/0xTerm";
pub const RELEASES_URL: &str = "https://api.github.com/repos/toxxxaka/0xTerm/releases";
/// Production Ed25519 public key (raw 32 bytes, hex). The private key is NOT
/// in this repository; see docs/acceptance/updater/README.md for signing.
pub const UPDATE_PUBLIC_KEY_HEX: &str = xterm_core::UPDATE_PUBLIC_KEY_HEX;

/// Trusted update public key. Only builds compiled with the isolated
/// `updater-e2e` feature (never release builds) may substitute the ephemeral
/// test key passed at compile time; see docs/acceptance/updater/README.md.
pub fn trusted_public_key_hex() -> &'static str {
    #[cfg(feature = "updater-e2e")]
    {
        if let Some(key) = option_env!("XTERM_UPDATE_PUBKEY_E2E") {
            if !key.is_empty() {
                return key;
            }
        }
    }
    UPDATE_PUBLIC_KEY_HEX
}

/// Only the isolated Windows updater E2E build may use a loopback mock API
/// and loopback download URLs. Release builds never enable this feature.
pub fn e2e_loopback(url: &str) -> bool {
    #[cfg(feature = "updater-e2e")]
    {
        return url.starts_with("http://127.0.0.1:") || url.starts_with("https://127.0.0.1:");
    }
    #[allow(unreachable_code)]
    {
        let _ = url;
        false
    }
}
pub const MANIFEST_SCHEMA: u32 = 1;
pub const HISTORY_FILE: &str = "updates-history.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    Stable,
    Pre,
}

/// Release entry shown in the Updates workspace.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    pub prerelease: bool,
    pub notes: String,
    pub url: String,
    pub published: String,
    #[serde(default)]
    pub release_id: u64,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// Signed update manifest. Field order is part of the canonical signing
/// representation and MUST stay in sync with `scripts/sign-update-manifest.py`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub version: String,
    pub channel: Channel,
    pub platform: String,
    pub arch: String,
    pub package_type: String,
    pub filename: String,
    pub size: u64,
    pub sha256: String,
    pub release_id: u64,
    pub release_url: String,
    pub published_at: String,
    pub notes: String,
    pub min_version: String,
    pub signature: String,
}

/// Payload without the signature, used for canonical serialization.
#[derive(Serialize)]
struct ManifestPayload<'a> {
    schema: u32,
    version: &'a str,
    channel: Channel,
    platform: &'a str,
    arch: &'a str,
    package_type: &'a str,
    filename: &'a str,
    size: u64,
    sha256: &'a str,
    release_id: u64,
    release_url: &'a str,
    published_at: &'a str,
    notes: &'a str,
    min_version: &'a str,
}

impl Manifest {
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        let payload = ManifestPayload {
            schema: self.schema,
            version: &self.version,
            channel: self.channel,
            platform: &self.platform,
            arch: &self.arch,
            package_type: &self.package_type,
            filename: &self.filename,
            size: self.size,
            sha256: &self.sha256,
            release_id: self.release_id,
            release_url: &self.release_url,
            published_at: &self.published_at,
            notes: &self.notes,
            min_version: &self.min_version,
        };
        Ok(serde_json::to_vec(&payload)?)
    }
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub release: Release,
    pub manifest: Manifest,
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn decode_pubkey(hex: &str) -> Result<Vec<u8>> {
    let bytes = hex_decode(hex).context("Invalid update public key encoding")?;
    ensure!(bytes.len() == 32, "Update public key must be 32 bytes");
    Ok(bytes)
}

/// Verify an Ed25519 signature over the canonical manifest payload.
pub fn verify_signature(manifest: &Manifest, public_key_hex: &str) -> Result<()> {
    let key = decode_pubkey(public_key_hex)?;
    let sig =
        hex_decode(&manifest.signature).context("Update manifest signature is not valid hex")?;
    ensure!(
        sig.len() == 64,
        "Update manifest signature must be 64 bytes"
    );
    let payload = manifest.canonical_bytes()?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&payload, &sig)
        .map_err(|_| {
            anyhow::anyhow!(
                "Update manifest signature verification failed. The release metadata was tampered with or signed by an untrusted key."
            )
        })
}

pub fn parse_manifest(body: &str) -> Result<Manifest> {
    let manifest: Manifest =
        serde_json::from_str(body).context("Malformed update manifest JSON")?;
    ensure!(
        manifest.schema == MANIFEST_SCHEMA,
        "Unsupported update manifest schema {}",
        manifest.schema
    );
    Ok(manifest)
}

/// Validate signed manifest fields against the running application and
/// requested channel. Fails closed on every mismatch.
pub fn validate_manifest(
    manifest: &Manifest,
    channel: Channel,
    installed_version: &str,
    release: &Release,
    public_key_hex: &str,
) -> Result<()> {
    verify_signature(manifest, public_key_hex)?;
    ensure!(
        manifest.platform == current_platform() && manifest.arch == current_arch(),
        "Update is for {}/{} but this build is {}/{}",
        manifest.platform,
        manifest.arch,
        current_platform(),
        current_arch()
    );
    ensure!(
        manifest.channel == channel
            || (channel == Channel::Pre && manifest.channel == Channel::Stable),
        "Update channel mismatch"
    );
    ensure!(
        manifest.release_id == release.release_id,
        "Update manifest release id does not match the GitHub release"
    );
    ensure!(
        normalize_version(&manifest.version) == normalize_version(&release.version),
        "Update manifest version {} does not match release {}",
        manifest.version,
        release.version
    );
    ensure!(
        !release.prerelease || channel == Channel::Pre,
        "Pre-release updates require the Preview channel"
    );
    ensure!(
        is_newer(&manifest.version, installed_version),
        "Update version {} is not newer than installed {}; downgrade refused",
        manifest.version,
        installed_version
    );
    if !manifest.min_version.trim().is_empty() {
        ensure!(
            !is_newer(&manifest.min_version, installed_version),
            "This update requires at least version {}",
            manifest.min_version
        );
    }
    let expected_type = expected_package_type();
    ensure!(
        manifest.package_type == expected_type,
        "Unsupported package type {} (expected {})",
        manifest.package_type,
        expected_type
    );
    ensure!(
        valid_filename(&manifest.filename),
        "Unsafe update filename in manifest"
    );
    ensure!(manifest.size > 0, "Update package size is zero");
    let digest = manifest.sha256.trim().to_ascii_lowercase();
    ensure!(
        digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
        "Malformed SHA-256 in update manifest"
    );
    let tag_url = format!(
        "https://github.com/{REPO}/releases/tag/v{}",
        normalize_version(&manifest.version)
    );
    let tag_url_raw = format!(
        "https://github.com/{REPO}/releases/tag/{}",
        manifest.version
    );
    ensure!(
        manifest.release_url == tag_url || manifest.release_url == tag_url_raw,
        "Unexpected release URL in manifest"
    );
    Ok(())
}

pub fn current_platform() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub fn current_arch() -> &'static str {
    std::env::consts::ARCH
}

pub fn expected_package_type() -> &'static str {
    if cfg!(windows) {
        "windows-inno-installer"
    } else if cfg!(target_os = "macos") {
        "macos-dmg"
    } else {
        "linux-tar"
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMode {
    /// Installed Windows per-user/per-machine Inno Setup installation.
    WindowsInstalled,
    /// Portable or development build: automatic installation is unsupported.
    Portable,
    /// Non-Windows build: downloads can be verified, installer is unavailable.
    UnsupportedPlatform,
}

/// Detect portable mode conservatively. On Windows an existing Inno
/// uninstaller next to the executable marks an installed copy; the dev tree
/// and archives without it are treated as portable.
pub fn install_mode() -> InstallMode {
    if !cfg!(windows) {
        return InstallMode::UnsupportedPlatform;
    }
    if std::env::var_os("XTERM_PORTABLE").is_some() {
        return InstallMode::Portable;
    }
    let portable_marker = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("portable.txt")));
    if portable_marker.as_ref().is_some_and(|p| p.exists()) {
        return InstallMode::Portable;
    }
    let installed = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("unins000.exe").exists()))
        .unwrap_or(false);
    if installed {
        InstallMode::WindowsInstalled
    } else {
        InstallMode::Portable
    }
}

/// Only a single safe filename is accepted for staging/download.
pub fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 180
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        && !name.contains("..")
}

/// Restrict update downloads to HTTPS GitHub release endpoints for this repo.
pub fn validate_download_url(url: &str, version: &str, filename: &str) -> Result<()> {
    ensure!(
        !url.contains('@') && !url.contains(' '),
        "Malformed update URL"
    );
    ensure!(
        url.ends_with(&format!("/{filename}")),
        "Update URL file name does not match the manifest"
    );
    if e2e_loopback(url) {
        return Ok(());
    }
    let prefix = format!(
        "https://github.com/{REPO}/releases/download/v{}/",
        normalize_version(version)
    );
    let prefix_plain = format!(
        "https://github.com/{REPO}/releases/download/{}/",
        version.trim()
    );
    ensure!(
        url.starts_with(&prefix) || url.starts_with(&prefix_plain),
        "Update URL is outside the trusted 0xTerm release download path"
    );
    Ok(())
}

pub fn validate_manifest_asset_url(url: &str, version: &str) -> Result<()> {
    ensure!(
        url.ends_with("-update.json") && !url.contains(".."),
        "Unexpected update manifest asset name"
    );
    ensure!(
        !url.contains('@') && !url.contains(' '),
        "Malformed manifest URL"
    );
    if e2e_loopback(url) {
        return Ok(());
    }
    let prefix = format!(
        "https://github.com/{REPO}/releases/download/v{}/",
        normalize_version(version)
    );
    let prefix_plain = format!(
        "https://github.com/{REPO}/releases/download/{}/",
        version.trim()
    );
    ensure!(
        url.starts_with(&prefix) || url.starts_with(&prefix_plain),
        "Manifest URL is outside the trusted 0xTerm release path"
    );
    Ok(())
}

fn validate_final_url(url: &str) -> Result<()> {
    let ok = url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
        || url.starts_with("https://objects.githubusercontent.com/")
        || url.starts_with("https://release-assets.githubusercontent.com/")
        || e2e_loopback(url);
    ensure!(ok, "Download redirected to an untrusted host");
    Ok(())
}

fn validate_final_api_url(url: &str) -> Result<()> {
    let ok = url.starts_with("https://api.github.com/repos/toxxxaka/0xTerm/releases")
        || e2e_loopback(url);
    ensure!(ok, "Update check redirected to an untrusted host");
    Ok(())
}

// ---------------------------------------------------------------------------
// Semantic versioning (major.minor.patch with optional pre-release / build)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PreId {
    Num(u64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pre: Vec<PreId>,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}
impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub fn normalize_version(version: &str) -> String {
    version.trim().trim_start_matches(['v', 'V']).to_owned()
}

pub fn parse_semver(version: &str) -> Option<SemVer> {
    let raw = normalize_version(version);
    let (core, rest) = raw.split_once('-').unwrap_or((&raw, ""));
    let core = core.split('+').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre_part = rest.split('+').next().unwrap_or("");
    let pre = if pre_part.is_empty() {
        Vec::new()
    } else {
        pre_part
            .split('.')
            .map(|id| {
                if let Ok(n) = id.parse::<u64>() {
                    PreId::Num(n)
                } else {
                    PreId::Text(id.to_ascii_lowercase())
                }
            })
            .collect()
    };
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// Backwards-compatible tuple helper for tests/UI.
pub fn version_tuple(version: &str) -> Option<(u64, u64, u64)> {
    let raw = normalize_version(version);
    let mut parts = raw.split(['.', '-', '+']);
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(available: &str, installed: &str) -> bool {
    match (parse_semver(available), parse_semver(installed)) {
        (Some(a), Some(b)) => a > b,
        _ => version_tuple(available)
            .zip(version_tuple(installed))
            .is_some_and(|(a, b)| a > b),
    }
}

// ---------------------------------------------------------------------------
// GitHub Releases discovery
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    id: u64,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

impl GhRelease {
    fn into_release(self) -> Release {
        Release {
            version: self.tag_name,
            prerelease: self.prerelease,
            notes: self.body.chars().take(6000).collect(),
            url: self.html_url,
            published: self.published_at.unwrap_or_default(),
            release_id: self.id,
            assets: self
                .assets
                .into_iter()
                .map(|a| Asset {
                    name: a.name,
                    browser_download_url: a.browser_download_url,
                    size: a.size,
                })
                .collect(),
        }
    }
}

/// Parse releases list and pick the highest newer release for the channel.
#[allow(dead_code)]
pub fn parse_releases(body: &str, channel: Channel) -> Result<Option<Release>> {
    let list: Vec<GhRelease> =
        serde_json::from_str(body).context("Некорректный ответ GitHub releases")?;
    let mut releases: Vec<Release> = list
        .into_iter()
        .filter(|r| !r.draft && (channel == Channel::Pre || !r.prerelease))
        .map(GhRelease::into_release)
        .collect();
    releases.sort_by(|a, b| {
        parse_semver(&b.version)
            .unwrap_or(SemVer {
                major: 0,
                minor: 0,
                patch: 0,
                pre: vec![],
            })
            .cmp(&parse_semver(&a.version).unwrap_or(SemVer {
                major: 0,
                minor: 0,
                patch: 0,
                pre: vec![],
            }))
    });
    Ok(releases.into_iter().next())
}

fn parse_releases_all(body: &str, channel: Channel) -> Result<Vec<Release>> {
    let list: Vec<GhRelease> =
        serde_json::from_str(body).context("Некорректный ответ GitHub releases")?;
    let mut releases: Vec<Release> = list
        .into_iter()
        .filter(|r| !r.draft && (channel == Channel::Pre || !r.prerelease))
        .map(GhRelease::into_release)
        .collect();
    releases.sort_by(|a, b| {
        parse_semver(&b.version)
            .unwrap_or(SemVer {
                major: 0,
                minor: 0,
                patch: 0,
                pre: vec![],
            })
            .cmp(&parse_semver(&a.version).unwrap_or(SemVer {
                major: 0,
                minor: 0,
                patch: 0,
                pre: vec![],
            }))
    });
    Ok(releases)
}

fn rate_limited(response: &ureq::Response) -> bool {
    response.status() == 403 && response.header("X-RateLimit-Remaining") == Some("0")
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(25))
        .redirects(5)
        .build()
}

fn fetch_text(url: &str, api: bool) -> Result<String> {
    let response = agent()
        .get(url)
        .set("Accept", "application/json")
        .set("User-Agent", "0xTerm-updater")
        .call()
        .map_err(|error| match &error {
            ureq::Error::Status(code, response) => {
                if *code == 403 && rate_limited(response) {
                    anyhow::anyhow!("GitHub API rate limit reached; try again later")
                } else if *code == 404 {
                    anyhow::anyhow!("Release asset not found (HTTP 404)")
                } else {
                    anyhow::anyhow!("GitHub responded with HTTP {code}")
                }
            }
            ureq::Error::Transport(t) => anyhow::anyhow!(
                "Network unavailable: {}",
                t.to_string().chars().take(180).collect::<String>()
            ),
        })?;
    let final_url = response.get_url().to_string();
    if api {
        validate_final_api_url(&final_url)?;
    } else {
        validate_final_url(&final_url)?;
    }
    response.into_string().context("Empty GitHub response")
}

fn fetch_api_text(url: &str) -> Result<String> {
    fetch_text(url, true)
}

fn fetch_asset_text(url: &str) -> Result<String> {
    fetch_text(url, false)
}

fn releases_api_url() -> String {
    #[cfg(feature = "updater-e2e")]
    {
        if let Ok(base) = std::env::var("XTERM_UPDATE_API_BASE") {
            if !base.is_empty() {
                return base;
            }
        }
    }
    RELEASES_URL.to_string()
}

pub fn fetch_releases(channel: Channel) -> Result<Vec<Release>> {
    let body = fetch_api_text(&format!("{}?per_page=30", releases_api_url()))?;
    parse_releases_all(&body, channel)
}

/// Artifact architecture label used in release asset file names.
pub fn artifact_arch() -> &'static str {
    if cfg!(windows) {
        "x64"
    } else {
        current_arch()
    }
}

fn platform_manifest_asset(release: &Release) -> Option<&Asset> {
    let primary = format!("-{}-{}-update.json", current_platform(), artifact_arch());
    let legacy = format!("-{}-{}-update.json", current_platform(), current_arch());
    release
        .assets
        .iter()
        .find(|a| a.name.ends_with(&primary))
        .or_else(|| release.assets.iter().find(|a| a.name.ends_with(&legacy)))
}

/// Find the newest eligible signed candidate for the channel.
pub fn find_candidate(channel: Channel, installed: &str) -> Result<Option<Candidate>> {
    let releases = fetch_releases(channel)?;
    for release in releases {
        if !is_newer(&release.version, installed) {
            continue;
        }
        let Some(asset) = platform_manifest_asset(&release) else {
            continue;
        };
        validate_manifest_asset_url(&asset.browser_download_url, &release.version)?;
        let body = fetch_asset_text(&asset.browser_download_url)?;
        let manifest = parse_manifest(&body)?;
        // Invalid signature on an apparently eligible release fails closed.
        validate_manifest(
            &manifest,
            channel,
            installed,
            &release,
            trusted_public_key_hex(),
        )?;
        return Ok(Some(Candidate { release, manifest }));
    }
    Ok(None)
}

/// Backwards-compatible release-only check used by tests/notifications.
#[allow(dead_code)]
pub fn fetch_latest(channel: Channel) -> Result<Release> {
    parse_releases(
        &fetch_api_text(&format!("{}?per_page=30", releases_api_url()))?,
        channel,
    )?
    .context("GitHub не вернул релизов для канала")
}

#[allow(clippy::large_enum_variant)]
pub enum CheckResult {
    UpToDate,
    Update(Candidate),
    Failed(String),
}

pub fn spawn_check(channel: Channel) -> std::sync::mpsc::Receiver<CheckResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("xterm-update-check".into())
        .spawn(move || {
            let result = match find_candidate(channel, xterm_core::VERSION) {
                Ok(Some(candidate)) => CheckResult::Update(candidate),
                Ok(None) => CheckResult::UpToDate,
                Err(e) => CheckResult::Failed(format!("{e:#}")),
            };
            let _ = tx.send(result);
        })
        .ok();
    rx
}

// ---------------------------------------------------------------------------
// Verified download into restricted staging directory
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum DownloadEvent {
    Stage(String),
    Progress {
        downloaded: u64,
        total: u64,
        speed_bps: u64,
    },
    Verified {
        path: PathBuf,
    },
    Failed(String),
    Cancelled,
}

pub struct DownloadHandle {
    pub rx: std::sync::mpsc::Receiver<DownloadEvent>,
    pub cancel: Arc<AtomicBool>,
}

pub fn staging_dir(version: &str) -> Result<PathBuf> {
    let v = normalize_version(version);
    ensure!(
        !v.is_empty()
            && v.len() <= 40
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')),
        "Invalid update version for staging"
    );
    let root = xterm_core::platform::config_root()?
        .join("updates")
        .join("staging");
    std::fs::create_dir_all(&root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700));
    }
    let dir = root.join(&v);
    match std::fs::symlink_metadata(&dir) {
        Ok(meta) => ensure!(
            meta.is_dir() && !meta.file_type().is_symlink(),
            "Unsafe staging directory"
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            }
        }
        Err(e) => return Err(e.into()),
    }
    Ok(dir)
}

/// Verify a staged file against manifest size and SHA-256.
pub fn verify_staged_file(path: &Path, manifest: &Manifest) -> Result<()> {
    let meta = std::fs::symlink_metadata(path).context("Staged update file is missing")?;
    ensure!(
        meta.is_file() && !meta.file_type().is_symlink(),
        "Staged update is not a regular file"
    );
    ensure!(meta.len() == manifest.size, "Update package size mismatch");
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let actual: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    ensure!(
        actual.eq_ignore_ascii_case(manifest.sha256.trim()),
        "Update package SHA-256 mismatch; the download was rejected"
    );
    Ok(())
}

/// Download and verify a candidate artifact in a background thread.
pub fn spawn_download(candidate: Candidate) -> Result<DownloadHandle> {
    let manifest = candidate.manifest.clone();
    let release = candidate.release.clone();
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == manifest.filename)
        .context("Release does not contain the artifact named by the manifest")?;
    ensure!(
        asset.size == 0 || asset.size == manifest.size,
        "Release asset size does not match the signed manifest"
    );
    let url = asset.browser_download_url.clone();
    validate_download_url(&url, &release.version, &manifest.filename)?;
    let dir = staging_dir(&manifest.version)?;
    let target = dir.join(&manifest.filename);
    match std::fs::symlink_metadata(&target) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink() && meta.is_file(),
                "Unsafe staged file"
            );
            std::fs::remove_file(&target)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_worker = cancel.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("xterm-update-download".into())
        .spawn(move || {
            let result = download_worker(&url, &manifest, &target, &tx, &cancel_worker);
            match result {
                Ok(()) => {
                    let _ = tx.send(DownloadEvent::Verified { path: target });
                }
                Err(e) => {
                    crate::logging::system("WARN", "updates", "download.failed", &format!("{e:#}"));
                    let _ = std::fs::remove_file(&target);
                    if cancel_worker.load(Ordering::Relaxed) {
                        let _ = tx.send(DownloadEvent::Cancelled);
                    } else {
                        let _ = tx.send(DownloadEvent::Failed(format!("{e:#}")));
                    }
                }
            }
        })
        .ok();
    Ok(DownloadHandle { rx, cancel })
}

fn download_worker(
    url: &str,
    manifest: &Manifest,
    target: &Path,
    tx: &std::sync::mpsc::Sender<DownloadEvent>,
    cancel: &AtomicBool,
) -> Result<()> {
    let _ = tx.send(DownloadEvent::Stage(
        "Connecting and verifying publisher signature…".into(),
    ));
    validate_download_url(url, &manifest.version, &manifest.filename)?;
    let response = agent()
        .get(url)
        .set("User-Agent", "0xTerm-updater")
        .call()
        .map_err(|e| anyhow::anyhow!("Download failed: {e}"))?;
    validate_final_url(response.get_url())?;
    let mut reader = response.into_reader();
    let mut file = {
        use std::fs::OpenOptions;
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(target)
            .with_context(|| format!("Cannot create staging file {}", target.display()))?
    };
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 65536];
    let started = Instant::now();
    let mut last_emit = Instant::now();
    let mut last_bytes = 0u64;
    let mut speed = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        let n = reader
            .read(&mut buf)
            .context("Update download interrupted")?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        ensure!(
            total <= manifest.size,
            "Downloaded data exceeds the manifest size; rejected"
        );
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n]).context("Write staged update")?;
        if last_emit.elapsed() >= Duration::from_millis(120) {
            let dt = last_emit.elapsed().as_secs_f64();
            if dt > 0.0 {
                speed = ((total - last_bytes) as f64 / dt) as u64;
            }
            last_emit = Instant::now();
            last_bytes = total;
            let _ = tx.send(DownloadEvent::Progress {
                downloaded: total,
                total: manifest.size,
                speed_bps: speed,
            });
        }
    }
    file.flush().ok();
    drop(file);
    ensure!(total == manifest.size, "Update package size mismatch");
    let digest = hasher.finalize();
    let actual: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    ensure!(
        actual.eq_ignore_ascii_case(manifest.sha256.trim()),
        "Update package SHA-256 mismatch; the download was rejected"
    );
    let dt = started.elapsed().as_secs_f64().max(0.001);
    let _ = tx.send(DownloadEvent::Progress {
        downloaded: total,
        total: manifest.size,
        speed_bps: (total as f64 / dt) as u64,
    });
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct HistoryEntry {
    pub time: u64,
    pub version: String,
    pub channel: Channel,
    pub status: String,
    pub detail: String,
}

pub fn load_history() -> Vec<HistoryEntry> {
    crate::session::read(HISTORY_FILE)
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub fn save_history(list: &[HistoryEntry]) -> Result<()> {
    crate::session::write(HISTORY_FILE, &list.to_vec())
}

pub fn record_history(entry: HistoryEntry) -> Result<()> {
    let mut list = load_history();
    list.push(entry);
    if list.len() > 20 {
        let drop = list.len() - 20;
        list.drain(0..drop);
    }
    save_history(&list)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024. * 1024.))
    }
}

/// Pending install plan consumed by the minimal `xterm-update-helper` binary
/// after the GUI and daemon exit. Also usable by Linux helper tests.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingInstall {
    pub schema: u32,
    pub version: String,
    pub installer_path: String,
    pub installer_sha256: String,
    pub installer_size: u64,
    pub install_dir: String,
    pub app_exe: String,
    pub wait_pid: u32,
    pub restart: bool,
    pub rollback_dir: String,
    pub log_path: String,
    pub result_path: String,
    pub created: u64,
    /// Canonical signed manifest payload (UTF-8 JSON in fixed field order).
    #[serde(default)]
    pub manifest_payload: String,
    /// Ed25519 signature hex over `manifest_payload`.
    #[serde(default)]
    pub manifest_signature: String,
}

pub fn pending_plan_path() -> Result<PathBuf> {
    let root = xterm_core::platform::config_root()?.join("updates");
    std::fs::create_dir_all(&root)?;
    Ok(root.join("pending-install.json"))
}

pub fn update_result_path() -> Result<PathBuf> {
    let root = xterm_core::platform::config_root()?.join("updates");
    std::fs::create_dir_all(&root)?;
    Ok(root.join("last-result.json"))
}

pub fn make_pending_install(
    candidate: &Candidate,
    staged: &Path,
    restart: bool,
) -> Result<PendingInstall> {
    verify_staged_file(staged, &candidate.manifest)?;
    let exe = std::env::current_exe().context("Cannot locate current executable")?;
    let exe_dir = exe
        .parent()
        .context("Executable has no install directory")?
        .to_path_buf();
    #[cfg(feature = "updater-e2e")]
    let install_dir = std::env::var("XTERM_UPDATE_E2E_INSTALL_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or(exe_dir);
    #[cfg(not(feature = "updater-e2e"))]
    let install_dir = exe_dir;
    let root = xterm_core::platform::config_root()?.join("updates");
    let rollback_dir = root
        .join("rollback")
        .join(normalize_version(&candidate.manifest.version));
    std::fs::create_dir_all(&rollback_dir)?;
    let app_exe = install_dir.join(if cfg!(windows) { "0xTerm.exe" } else { "xterm" });
    Ok(PendingInstall {
        schema: 1,
        version: normalize_version(&candidate.manifest.version),
        installer_path: staged.to_string_lossy().into_owned(),
        installer_sha256: candidate.manifest.sha256.to_ascii_lowercase(),
        installer_size: candidate.manifest.size,
        install_dir: install_dir.to_string_lossy().into_owned(),
        app_exe: app_exe.to_string_lossy().into_owned(),
        wait_pid: std::process::id(),
        restart,
        rollback_dir: rollback_dir.to_string_lossy().into_owned(),
        log_path: root
            .join(format!(
                "install-{}.log",
                normalize_version(&candidate.manifest.version)
            ))
            .to_string_lossy()
            .into_owned(),
        result_path: root.join("last-result.json").to_string_lossy().into_owned(),
        created: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        manifest_payload: String::from_utf8(candidate.manifest.canonical_bytes()?)
            .context("Manifest payload is not UTF-8")?,
        manifest_signature: candidate.manifest.signature.clone(),
    })
}

pub fn write_pending_install(plan: &PendingInstall) -> Result<PathBuf> {
    let path = pending_plan_path()?;
    crate::session::atomic(&path, &serde_json::to_vec_pretty(plan)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

pub fn helper_binary() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("Executable has no directory")?;
    let name = if cfg!(windows) {
        "xterm-update-helper.exe"
    } else {
        "xterm-update-helper"
    };
    let candidate = dir.join(name);
    if candidate.is_file() {
        return Ok(candidate);
    }
    // Development/test layout: target/<profile>/xterm -> sibling helper.
    ensure!(
        candidate.is_file(),
        "Installer helper {} is missing from the installation",
        candidate.display()
    );
    Ok(candidate)
}

/// Persistent updater log that survives GUI termination. Contains phases,
/// paths and exit codes only — never credentials or signed payloads.
pub fn updater_log_path() -> Result<PathBuf> {
    let root = xterm_core::platform::config_root()?.join("updates");
    std::fs::create_dir_all(&root)?;
    Ok(root.join("updater.log"))
}

pub fn append_updater_log(line: &str) {
    let Ok(path) = updater_log_path() else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "[{now}] {line}");
    }
}

pub fn read_updater_log_tail(max_lines: usize) -> String {
    let Ok(path) = updater_log_path() else {
        return String::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

/// Copy the helper out of the installation directory before launching it.
/// The Inno Setup installer replaces files in the installation directory; a
/// helper executing from inside that directory locks `xterm-update-helper.exe`
/// and can be terminated by the installer's Restart Manager instead of
/// verifying the result and restarting 0xTerm.
fn stage_helper_outside_install(helper: &Path) -> Result<PathBuf> {
    let root = xterm_core::platform::config_root()?
        .join("updates")
        .join("helper");
    std::fs::create_dir_all(&root)?;
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let dir = root.join(&nonce);
    std::fs::create_dir_all(&dir)?;
    let name = helper
        .file_name()
        .context("Update helper has no file name")?;
    let copy = dir.join(name);
    std::fs::copy(helper, &copy)
        .with_context(|| format!("Cannot stage update helper {}", copy.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o700));
    }
    // Best-effort cleanup of helper copies from older runs.
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.path() != dir
                && entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age.as_secs() > 24 * 3600)
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(copy)
}

/// Spawn the detached helper from a private copy outside the installation
/// directory so an in-place installer cannot lock or terminate it.
pub fn spawn_helper(plan_path: &Path) -> Result<()> {
    let helper = helper_binary()?;
    let staged = stage_helper_outside_install(&helper)?;
    append_updater_log(&format!(
        "gui: launching staged helper {} for plan {}",
        staged.display(),
        plan_path.display()
    ));
    let spawn = |breakaway: bool| -> Result<std::process::Child> {
        let mut cmd = std::process::Command::new(&staged);
        cmd.arg("--plan").arg(plan_path);
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::null());
        cmd.stderr(std::process::Stdio::null());
        if let Some(dir) = staged.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP (+ breakaway when the
            // parent happens to be inside a Job Object).
            let mut flags = 0x0000_0008 | 0x0000_0200;
            if breakaway {
                flags |= 0x0100_0000; // CREATE_BREAKAWAY_FROM_JOB
            }
            cmd.creation_flags(flags);
        }
        let _ = breakaway;
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            unsafe {
                cmd.pre_exec(xterm_core::detach);
            }
        }
        cmd.spawn()
            .with_context(|| format!("Cannot start update helper {}", staged.display()))
    };
    #[cfg(windows)]
    let child = match spawn(true) {
        Ok(child) => child,
        Err(first) => {
            append_updater_log(&format!(
                "gui: breakaway spawn failed ({}), retrying without breakaway",
                first
            ));
            spawn(false)?
        }
    };
    #[cfg(not(windows))]
    let child = spawn(false)?;
    append_updater_log(&format!("gui: helper started pid={}", child.id()));
    Ok(())
}

/// Single-instance install lock shared with `xterm-update-helper`.
pub fn install_lock_path() -> Result<PathBuf> {
    let root = xterm_core::platform::config_root()?.join("updates");
    std::fs::create_dir_all(&root)?;
    Ok(root.join("install.lock"))
}

/// Best-effort check whether a live update helper owns the install lock.
/// Locks older than 30 minutes are treated as stale crash leftovers.
pub fn install_locked() -> bool {
    let Ok(path) = install_lock_path() else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let mut words = text.split_whitespace();
    let created: u64 = words.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let holder = words.next().unwrap_or_default();
    let holder_pid = holder
        .strip_prefix("helper-")
        .and_then(|v| v.parse::<u32>().ok());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stale =
        now.saturating_sub(created) > 30 * 60 || holder_pid.is_some_and(|pid| !pid_alive(pid));
    if stale {
        let _ = std::fs::remove_file(&path);
        return false;
    }
    true
}

#[cfg(feature = "updater-e2e")]
pub fn update_e2e_cli(args: &[String]) -> Result<()> {
    let mut channel = Channel::Stable;
    let mut json_out: Option<PathBuf> = None;
    let mut apply = false;
    let mut restart = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--channel" => {
                i += 1;
                channel = match args.get(i).map(String::as_str) {
                    Some("pre") => Channel::Pre,
                    Some("stable") => Channel::Stable,
                    other => bail!("unknown channel {other:?}"),
                };
            }
            "--json-out" => {
                i += 1;
                json_out = args.get(i).map(PathBuf::from);
            }
            "--apply" => apply = true,
            "--restart" => restart = true,
            other => bail!("unknown --update-e2e option {other}"),
        }
        i += 1;
    }
    let installed = std::env::var("XTERM_UPDATE_E2E_INSTALLED")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| xterm_core::VERSION.to_string());
    let candidate =
        find_candidate(channel, &installed)?.context("No verified newer update is available")?;
    let manifest = candidate.manifest.clone();
    let handle = spawn_download(candidate.clone())?;
    let staged = loop {
        match handle.rx.recv().context("download worker stopped")? {
            DownloadEvent::Verified { path } => break path,
            DownloadEvent::Failed(e) => bail!("download failed: {e}"),
            DownloadEvent::Cancelled => bail!("download cancelled"),
            _ => {}
        }
    };
    let mut plan = make_pending_install(&candidate, &staged, restart)?;
    plan.wait_pid = 0;
    let plan_path = write_pending_install(&plan)?;
    let mut summary = serde_json::json!({
        "installed": installed,
        "version": manifest.version,
        "channel": manifest.channel,
        "staged": staged,
        "plan": plan_path,
        "sha256": manifest.sha256,
        "size": manifest.size,
    });
    if apply {
        let helper = helper_binary()?;
        let status = std::process::Command::new(&helper)
            .arg("--plan")
            .arg(&plan_path)
            .status()
            .context("cannot run update helper")?;
        let result: Option<serde_json::Value> = std::fs::read_to_string(&plan.result_path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok());
        summary["helper_exit"] = serde_json::json!(status.code());
        summary["result"] = serde_json::json!(result);
    }
    let text = serde_json::to_string_pretty(&summary)?;
    println!("{text}");
    if let Some(path) = json_out {
        std::fs::write(path, text)?;
    }
    Ok(())
}

pub fn take_update_result() -> Option<serde_json::Value> {
    let path = update_result_path().ok()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let value = serde_json::from_str::<serde_json::Value>(&text).ok();
    if value.is_some() {
        let _ = std::fs::remove_file(&path);
    }
    value
}

pub fn write_update_failure_result(version: &str, detail: &str) {
    let Ok(path) = update_result_path() else {
        return;
    };
    let value = serde_json::json!({
        "status": "failed",
        "version": version,
        "detail": detail,
        "time": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    });
    if let Ok(bytes) = serde_json::to_vec_pretty(&value) {
        let _ = std::fs::write(path, bytes);
    }
}

pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        Path::new("/proc").join(pid.to_string()).exists()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return false;
            }
            let r = WaitForSingleObject(handle, 0);
            CloseHandle(handle);
            r == WAIT_TIMEOUT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    // TEST-ONLY key pair. Never trusted by the application.
    const TEST_PKCS8_B64: &str = "MC4CAQAwBQYDK2VwBCIEIHp3uI/PGYDpKXk3j6y5HHP6MNFAwPYGn/+BC4cRIZ+8";
    const TEST_PUB_HEX: &str = "46db00748f9ed5d0afccdf431f88eabe03258c30f3b68bddaf34bb68f21db662";

    fn b64_decode(s: &str) -> Vec<u8> {
        let table = |c: u8| -> u8 {
            match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => 0,
            }
        };
        let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let mut out = Vec::new();
        for chunk in clean.chunks(4) {
            if chunk.len() < 2 {
                break;
            }
            let a = table(chunk[0]);
            let b = table(chunk[1]);
            out.push((a << 2) | (b >> 4));
            if chunk.len() > 2 {
                let c = table(chunk[2]);
                out.push((b << 4) | (c >> 2));
                if chunk.len() > 3 {
                    let d = table(chunk[3]);
                    out.push((c << 6) | d);
                }
            }
        }
        out
    }

    fn test_sign(mut manifest: Manifest) -> Manifest {
        let pkcs8 = b64_decode(TEST_PKCS8_B64);
        let pair = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&pkcs8).expect("test pkcs8");
        assert_eq!(
            pair.public_key().as_ref(),
            hex_decode(TEST_PUB_HEX).unwrap().as_slice()
        );
        manifest.signature = String::new();
        let payload = manifest.canonical_bytes().unwrap();
        let sig = pair.sign(&payload);
        manifest.signature = sig.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        manifest
    }

    fn sample_manifest() -> Manifest {
        Manifest {
            schema: 1,
            version: "1.0.9".into(),
            channel: Channel::Stable,
            platform: current_platform().into(),
            arch: current_arch().into(),
            package_type: expected_package_type().into(),
            filename: format!(
                "0xTerm-v1.0.9-{}-{}-update.bin",
                current_platform(),
                current_arch()
            ),
            size: 4,
            sha256: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".into(),
            release_id: 77,
            release_url: format!("https://github.com/{REPO}/releases/tag/v1.0.9"),
            published_at: "2026-12-21T00:00:00Z".into(),
            notes: "Test release".into(),
            min_version: "1.0.0".into(),
            signature: String::new(),
        }
    }

    fn sample_release() -> Release {
        let m = sample_manifest();
        Release {
            version: "v1.0.9".into(),
            prerelease: false,
            notes: m.notes.clone(),
            url: m.release_url.clone(),
            published: m.published_at.clone(),
            release_id: 77,
            assets: vec![Asset {
                name: m.filename.clone(),
                browser_download_url: format!(
                    "https://github.com/{REPO}/releases/download/v1.0.9/{}",
                    m.filename
                ),
                size: 4,
            }],
        }
    }

    fn signed_manifest(body_override: impl FnOnce(&mut Manifest)) -> (Manifest, Release) {
        let mut m = sample_manifest();
        body_override(&mut m);
        let m = test_sign(m);
        let mut r = sample_release();
        r.version = format!("v{}", m.version);
        r.release_id = m.release_id;
        r.assets[0].name = m.filename.clone();
        r.assets[0].browser_download_url = format!(
            "https://github.com/{REPO}/releases/download/v{}/{}",
            m.version, m.filename
        );
        (m, r)
    }

    #[test]
    fn positive_and_negative_signature() {
        let (m, r) = signed_manifest(|_| {});
        assert!(validate_manifest(&m, Channel::Stable, "1.0.8", &r, TEST_PUB_HEX).is_ok());
        // Tampered field invalidates signature.
        let mut tampered = m.clone();
        tampered.notes.push('!');
        assert!(verify_signature(&tampered, TEST_PUB_HEX).is_err());
        // Wrong key rejected.
        let other = "0000000000000000000000000000000000000000000000000000000000000000";
        assert!(verify_signature(&m, other).is_err());
        // Malformed signature rejected.
        let mut bad = m.clone();
        bad.signature = "zz".into();
        assert!(verify_signature(&bad, TEST_PUB_HEX).is_err());
        // Production key does not trust the test key.
        assert!(verify_signature(&m, UPDATE_PUBLIC_KEY_HEX).is_err());
    }

    #[test]
    fn manifest_binding_rejects_mismatches() {
        let (m, r) = signed_manifest(|_| {});
        assert!(validate_manifest(&m, Channel::Stable, "1.0.9", &r, TEST_PUB_HEX).is_err());
        assert!(validate_manifest(&m, Channel::Stable, "1.1.0", &r, TEST_PUB_HEX).is_err());
        let mut wrong_platform = r.clone();
        wrong_platform.release_id = 78;
        assert!(
            validate_manifest(&m, Channel::Stable, "1.0.8", &wrong_platform, TEST_PUB_HEX).is_err()
        );
        let mut wrong_channel = m.clone();
        wrong_channel.channel = Channel::Pre;
        let wrong_channel = test_sign(wrong_channel);
        assert!(
            validate_manifest(&wrong_channel, Channel::Stable, "1.0.8", &r, TEST_PUB_HEX).is_err()
        );
        let (traversal, r2) = signed_manifest(|m| m.filename = "../evil.exe".into());
        assert!(
            validate_manifest(&traversal, Channel::Stable, "1.0.8", &r2, TEST_PUB_HEX).is_err()
        );
        let (future_min, r3) = signed_manifest(|m| m.min_version = "2.0.0".into());
        assert!(
            validate_manifest(&future_min, Channel::Stable, "1.0.8", &r3, TEST_PUB_HEX).is_err()
        );
    }

    #[test]
    fn url_policy_and_filenames() {
        let f = "0xTerm-v1.0.9-windows-x64-setup.exe";
        assert!(validate_download_url(
            &format!("https://github.com/{REPO}/releases/download/v1.0.9/{f}"),
            "v1.0.9",
            f
        )
        .is_ok());
        assert!(validate_download_url(
            &format!("http://github.com/{REPO}/releases/download/v1.0.9/{f}"),
            "1.0.9",
            f
        )
        .is_err());
        assert!(validate_download_url(
            &format!("https://evil.example/{REPO}/releases/download/v1.0.9/{f}"),
            "1.0.9",
            f
        )
        .is_err());
        assert!(validate_download_url(
            "https://github.com/toxxxaka/0xTerm/releases/download/v1.0.9/other.exe",
            "1.0.9",
            f
        )
        .is_err());
        assert!(valid_filename("0xTerm-v1.0.9-windows-x64-setup.exe"));
        assert!(!valid_filename("../x"));
        assert!(!valid_filename("a/b"));
        assert!(!valid_filename(".hidden"));
        assert!(!valid_filename(""));
    }

    #[test]
    fn semver_ordering() {
        assert!(is_newer("v1.0.7", "1.0.6"));
        assert!(is_newer("1.1.0", "v1.0.99"));
        assert!(!is_newer("1.0.6", "1.0.6"));
        assert!(!is_newer("1.0", "1.0.6"));
        assert!(is_newer("2.0.0-rc1", "1.9.9"));
        assert!(!is_newer("1.0.0-rc.1", "1.0.0"));
        assert!(is_newer("1.0.0", "1.0.0-rc.2"));
        assert!(is_newer("1.0.0-rc.2", "1.0.0-rc.1"));
        assert!(is_newer("1.0.0-rc.10", "1.0.0-rc.2"));
        assert!(!is_newer("abc", "1.0.0"));
        assert_eq!(version_tuple("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(version_tuple("1.2"), Some((1, 2, 0)));
    }

    const SAMPLE: &str = r#"[
        {"tag_name":"v1.0.7","prerelease":false,"draft":false,"body":"stable notes","html_url":"https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.7","published_at":"2026-11-20T10:00:00Z","id":1},
        {"tag_name":"v1.1.0","prerelease":true,"draft":false,"body":"beta notes","html_url":"https://github.com/toxxxaka/0xTerm/releases/tag/v1.1.0","published_at":"2026-12-01T10:00:00Z","id":2},
        {"tag_name":"v1.0.8","prerelease":false,"draft":true,"body":"draft","html_url":"","published_at":null,"id":3}
    ]"#;

    #[test]
    fn parse_releases_by_channel() {
        let stable = parse_releases(SAMPLE, Channel::Stable).unwrap().unwrap();
        assert_eq!(stable.version, "v1.0.7");
        assert!(!stable.prerelease);
        assert!(stable.notes.contains("stable notes"));
        let pre = parse_releases(SAMPLE, Channel::Pre).unwrap().unwrap();
        assert_eq!(pre.version, "v1.1.0");
        assert!(pre.prerelease);
        assert!(parse_releases("[]", Channel::Stable).unwrap().is_none());
        assert!(parse_releases("{broken", Channel::Stable).is_err());
    }

    #[test]
    fn release_notes_are_truncated() {
        let entry = format!(
            r#"{{"tag_name":"v9.0.0","prerelease":false,"draft":false,"body":"{}","html_url":"","published_at":null,"id":9}}"#,
            "x".repeat(10_000)
        );
        let long = format!("[{entry}]");
        let release = parse_releases(&long, Channel::Stable).unwrap().unwrap();
        assert_eq!(release.version, "v9.0.0");
        assert!(release.notes.chars().count() <= 6000);
    }

    #[test]
    fn staged_file_verification() {
        let dir = std::env::temp_dir().join(format!("xterm-upd-verify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pkg.bin");
        std::fs::write(&path, b"test").unwrap();
        let mut m = sample_manifest();
        // sha256("test")
        m.sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08".into();
        assert!(verify_staged_file(&path, &m).is_ok());
        std::fs::write(&path, b"tampered").unwrap();
        assert!(verify_staged_file(&path, &m).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
