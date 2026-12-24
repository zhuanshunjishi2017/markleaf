// GitHub release metadata and the verified package download shared by the GTK entry points.
use std::cmp::Ordering;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::glib::translate::IntoGlib;
use gtk::prelude::InputStreamExtManual;
use gtk::{gio, glib};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use soup::prelude::*;

pub const RELEASES: &str = "https://github.com/zhuanshunjishi2017/markleaf/releases";
const LATEST_API: &str = "https://api.github.com/repos/zhuanshunjishi2017/markleaf/releases/latest";
const MAX_RELEASE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;
static RETRY_AFTER: AtomicU64 = AtomicU64::new(0);

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn current_build() -> Option<u64> {
    option_env!("MARKLEAF_BUILD_NUMBER").and_then(|number| number.parse().ok())
}

pub fn installed_format() -> Option<&'static str> {
    let exe = std::env::current_exe().ok()?;
    if exe != Path::new("/usr/bin/markleaf") {
        return Some("AppImage");
    }
    match fs::read_to_string("/usr/share/markleaf/package-format").ok()?.trim() {
        "deb" => Some("deb"),
        "rpm" => Some("rpm"),
        _ => None,
    }
}

pub fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").is_file()
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Release {
    tag_name: String,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Availability {
    Update,
    Current,
    MissingBuild,
}

#[derive(Debug)]
pub enum CheckError {
    Network(String),
    RateLimited,
    InvalidRelease,
}

#[derive(Debug)]
pub enum DownloadError {
    Network(String),
    Verification,
    Io(io::Error),
}

impl From<io::Error> for DownloadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(error) => write!(f, "{error}"),
            Self::Verification => f.write_str("Package size or SHA-256 mismatch"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

#[derive(Debug)]
pub struct UpdatePackage {
    name: String,
    url: String,
    bytes: u64,
    sha256: String,
}

fn numeric_version(tag: &str) -> Option<Vec<u64>> {
    if tag.len() > 48 {
        return None;
    }
    let value = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let mut parts: Vec<u64> = value
        .split('.')
        .map(|part| {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        })
        .collect::<Option<_>>()?;
    while parts.last() == Some(&0) {
        parts.pop();
    }
    Some(parts)
}

impl Release {
    pub fn parse(bytes: &[u8]) -> Result<Self, CheckError> {
        let result: Self = serde_json::from_slice(bytes).map_err(|_| CheckError::InvalidRelease)?;
        numeric_version(&result.tag_name).ok_or(CheckError::InvalidRelease)?;
        Ok(result)
    }

    pub fn tag(&self) -> &str {
        &self.tag_name
    }

    pub fn page_url(&self) -> String {
        format!("{RELEASES}/tag/{}", self.tag())
    }

    pub fn preview(&self) -> String {
        let lines: Vec<_> = self
            .body
            .as_deref()
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(6)
            .collect();
        let text = lines.join("\n");
        let mut chars = text.chars();
        let mut preview = chars.by_ref().take(280).collect::<String>();
        if chars.next().is_some() {
            preview.push('…');
        }
        preview
    }

    fn build(&self) -> Option<u64> {
        self.assets
            .iter()
            .filter_map(|asset| {
                let name = asset.name.to_ascii_lowercase();
                let digits = name.strip_prefix("markleaf-build-")?.strip_suffix(".txt")?;
                if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                digits.parse().ok()
            })
            .max()
    }

    pub fn availability(&self, version: &str, build: Option<u64>) -> Availability {
        match numeric_version(self.tag()).cmp(&numeric_version(version)) {
            Ordering::Greater => Availability::Update,
            Ordering::Less => Availability::Current,
            Ordering::Equal => match (self.build(), build) {
                (Some(released), Some(current)) if released > current => Availability::Update,
                (Some(_), Some(_)) => Availability::Current,
                _ => Availability::MissingBuild,
            },
        }
    }

    pub fn is_skipped(&self, skipped_tag: Option<&str>) -> bool {
        skipped_tag.and_then(numeric_version) == numeric_version(self.tag())
    }

    pub fn package(&self, arch: &str, format: &str) -> Option<UpdatePackage> {
        let cpu = match arch {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => return None,
        };
        if !matches!(format, "AppImage" | "deb" | "rpm") {
            return None;
        }
        let version = self.tag().trim_start_matches(['v', 'V']);
        let expected = format!("MarkLeaf-{version}-linux-{cpu}.{format}");
        // Linux 1.7.10 used the native architecture spelling in release filenames.
        let legacy = (cpu == "x64").then(|| format!("MarkLeaf-{version}-linux-x86_64.{format}"));
        self.assets.iter().find_map(|asset| {
            if asset.name != expected && Some(&asset.name) != legacy.as_ref() {
                return None;
            }
            if !(1..=MAX_PACKAGE_BYTES).contains(&asset.size) {
                return None;
            }
            let sha256 = asset.digest.as_deref()?.strip_prefix("sha256:")?;
            if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            Some(UpdatePackage {
                name: asset.name.clone(),
                url: format!("{RELEASES}/download/{}/{}", self.tag(), asset.name),
                bytes: asset.size,
                sha256: sha256.to_ascii_lowercase(),
            })
        })
    }
}

fn unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn rate_limit_deadline(
    status: i32,
    remaining: Option<&str>,
    retry_after: Option<u64>,
    reset: Option<u64>,
    now: u64,
) -> Option<u64> {
    let exhausted = remaining == Some("0");
    if status != 429 && !(status == 403 && (exhausted || retry_after.is_some())) {
        return None;
    }
    let retry_at = retry_after.map(|seconds| now.saturating_add(seconds));
    let reset_at = reset.filter(|&time| exhausted && time > now);
    retry_at
        .into_iter()
        .chain(reset_at)
        .max()
        .or_else(|| Some(now.saturating_add(60)))
}

fn response(url: &str, timeout: u32, accept: &str) -> Result<gio::InputStream, CheckError> {
    let session = soup::Session::new();
    session.set_timeout(timeout);
    session.set_user_agent("MarkLeaf-Linux");
    let message =
        soup::Message::new("GET", url).map_err(|error| CheckError::Network(error.to_string()))?;
    if let Some(headers) = message.request_headers() {
        headers.replace("Accept", accept);
        headers.replace("Cache-Control", "no-cache");
    }
    let stream = session
        .send(&message, None::<&gio::Cancellable>)
        .map_err(|error| CheckError::Network(error.to_string()))?;
    let https = message
        .uri()
        .is_some_and(|uri| uri.scheme().as_str() == "https");
    let status = message.status();
    if url == LATEST_API && https {
        if let Some(headers) = message.response_headers() {
            let remaining = headers.one("x-ratelimit-remaining");
            let retry = headers
                .one("retry-after")
                .and_then(|value| value.parse().ok());
            let reset = headers
                .one("x-ratelimit-reset")
                .and_then(|value| value.parse().ok());
            if let Some(deadline) = rate_limit_deadline(
                status.into_glib(),
                remaining.as_deref(),
                retry,
                reset,
                unix_time(),
            ) {
                RETRY_AFTER.store(deadline, AtomicOrdering::Relaxed);
                return Err(CheckError::RateLimited);
            }
        }
    }
    if status != soup::Status::Ok || !https {
        return Err(CheckError::Network(format!(
            "unexpected response {status:?}"
        )));
    }
    Ok(stream)
}

pub fn fetch_latest() -> Result<Release, CheckError> {
    if unix_time() < RETRY_AFTER.load(AtomicOrdering::Relaxed) {
        return Err(CheckError::RateLimited);
    }
    let stream = response(LATEST_API, 15, "application/vnd.github+json")?;
    let mut bytes = Vec::new();
    stream
        .into_read()
        .take(MAX_RELEASE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| CheckError::Network(error.to_string()))?;
    if bytes.len() as u64 > MAX_RELEASE_BYTES {
        return Err(CheckError::InvalidRelease);
    }
    Release::parse(&bytes)
}

impl UpdatePackage {
    pub fn download(&self) -> Result<PathBuf, DownloadError> {
        let dir = glib::user_special_dir(glib::UserDirectory::Downloads)
            .unwrap_or_else(|| glib::home_dir().join("Downloads"));
        let stream =
            response(&self.url, 60, "application/octet-stream").map_err(|error| match error {
                CheckError::Network(message) => DownloadError::Network(message),
                _ => DownloadError::Network(format!("{error:?}")),
            })?;
        self.store(stream.into_read(), &dir)
    }

    fn store(&self, mut source: impl Read, dir: &Path) -> Result<PathBuf, DownloadError> {
        fs::create_dir_all(dir)?;
        let temporary = dir.join(format!(
            ".markleaf-update-{}.part",
            glib::uuid_string_random()
        ));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        let result = self
            .write_verified(&mut source, file)
            .and_then(|()| self.publish(&temporary, dir));
        if let Err(error) = fs::remove_file(&temporary) {
            log::warn!("[updates] cannot remove {}: {error}", temporary.display());
        }
        result
    }

    fn write_verified(&self, source: &mut impl Read, mut file: File) -> Result<(), DownloadError> {
        let mut total = 0;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let length = source
                .read(&mut buffer)
                .map_err(|error| DownloadError::Network(error.to_string()))?;
            if length == 0 {
                break;
            }
            total += length as u64;
            if total > self.bytes {
                return Err(DownloadError::Verification);
            }
            hash.update(&buffer[..length]);
            file.write_all(&buffer[..length])?;
        }
        if total != self.bytes || format!("{:x}", hash.finalize()) != self.sha256 {
            return Err(DownloadError::Verification);
        }
        if self.name.ends_with(".AppImage") {
            file.set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        file.sync_all()?;
        Ok(())
    }

    fn publish(&self, temporary: &Path, dir: &Path) -> Result<PathBuf, DownloadError> {
        let (basename, extension) = self.name.rsplit_once('.').ok_or(DownloadError::Verification)?;
        for index in 0..1000 {
            let target = if index == 0 {
                dir.join(&self.name)
            } else {
                dir.join(format!("{basename} ({index}).{extension}"))
            };
            match fs::hard_link(temporary, &target) {
                Ok(()) => return Ok(target),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "no unique package file name").into())
    }
}

#[cfg(test)]
mod tests;
