mod archive;
mod catalog_generated;
mod names;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gtk::gio;
use gtk::prelude::*;
use sha2::{Digest, Sha256};
use soup::prelude::*;

use archive::Archive;
pub use catalog_generated::{PACKS, RELEASE_TAG};

const MAX_ARCHIVE: usize = 128 * 1024 * 1024;
const LICENSE_FILE: &str = "LICENSE.txt";
const FONT_ROUTE: &str = "markleaf://editor/optional-font/";

pub struct Face {
    pub families: &'static [&'static str],
    pub weight: &'static str,
    pub style: &'static str,
}

pub struct FontFile {
    pub name: &'static str,
    pub postscript: &'static str,
    pub face: Option<Face>,
}

pub struct License {
    pub name: &'static str,
    pub url: &'static str,
    pub file_name: Option<&'static str>,
}

pub struct Pack {
    pub id: &'static str,
    pub style_id: &'static str,
    pub display_name: &'static str,
    pub asset_name: &'static str,
    pub sha256: &'static str,
    pub license: Option<License>,
    pub unavailable_reason: Option<&'static str>,
    pub files: &'static [FontFile],
}

impl Pack {
    pub fn installable(&self) -> bool {
        self.license.is_some() && self.unavailable_reason.is_none()
    }

    pub fn asset_url(&self) -> String {
        format!(
            "https://github.com/zhuanshunjishi2017/markleaf/releases/download/{RELEASE_TAG}/{}",
            self.asset_name
        )
    }

    pub fn families(&self) -> Vec<&'static str> {
        let mut result = Vec::new();
        for face in self.files.iter().filter_map(|file| file.face.as_ref()) {
            for &family in face.families {
                if !result.contains(&family) {
                    result.push(family);
                }
            }
        }
        result
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    Partial,
    Installed,
}

#[derive(Debug)]
pub enum InstallError {
    Busy,
    Unavailable,
    Network(String),
    Checksum,
    Archive,
    Io(std::io::Error),
}

impl From<std::io::Error> for InstallError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => formatter.write_str("font installation already running"),
            Self::Unavailable => formatter.write_str("font pack unavailable"),
            Self::Network(error) => write!(formatter, "download failed: {error}"),
            Self::Checksum => formatter.write_str("font archive SHA-256 mismatch"),
            Self::Archive => formatter.write_str("invalid font archive or PostScript name"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

pub fn root() -> PathBuf {
    gtk::glib::user_data_dir()
        .join("markleaf/fonts")
        .join(RELEASE_TAG)
}

fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|data| {
        data.is_file() && data.len() > 0 && data.len() <= archive::MAX_ENTRY as u64
    })
}

pub fn status_at(root: &Path, pack: &Pack) -> Status {
    let path = root.join(pack.id);
    if !fs::symlink_metadata(&path).is_ok_and(|data| data.is_dir()) {
        return Status::Missing;
    }
    let complete = pack
        .files
        .iter()
        .all(|file| regular_file(&path.join(file.name)))
        && pack
            .license
            .as_ref()
            .and_then(|license| license.file_name)
            .is_none_or(|_| regular_file(&path.join(LICENSE_FILE)));
    if complete {
        Status::Installed
    } else {
        Status::Partial
    }
}

pub fn status(pack: &Pack) -> Status {
    status_at(&root(), pack)
}

fn validate_entries<'a>(
    expected: &[&str],
    license: Option<&str>,
    names: impl IntoIterator<Item = &'a str>,
) -> Result<(HashMap<&'a str, usize>, Option<usize>), InstallError> {
    let mut matches = HashMap::new();
    let mut license_index = None;
    for (index, name) in names.into_iter().enumerate() {
        if name.is_empty()
            || name.starts_with('/')
            || name.contains(['\\', ':', '\0'])
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(InstallError::Archive);
        }
        if name.ends_with('/') {
            continue;
        }
        let base = name.rsplit('/').next().unwrap_or(name);
        if Some(base) == license {
            if license_index.replace(index).is_some() {
                return Err(InstallError::Archive);
            }
        } else if base.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "ttf" | "otf" | "ttc" | "otc"
            )
        }) && (!expected.contains(&base) || matches.insert(base, index).is_some())
        {
            return Err(InstallError::Archive);
        }
    }
    if matches.len() != expected.len() || (license.is_some() && license_index.is_none()) {
        return Err(InstallError::Archive);
    }
    Ok((matches, license_index))
}

static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// The worker owns an entire install, including download, so a second window
/// cannot remove or replace a pack while it is being installed.
pub fn install(pack: &'static Pack) -> Result<(), InstallError> {
    if !pack.installable() {
        return Err(InstallError::Unavailable);
    }
    let _guard = WRITE_LOCK.try_lock().map_err(|_| InstallError::Busy)?;
    let root = root();
    if status_at(&root, pack) == Status::Installed {
        return Ok(());
    }
    let bytes = download(&pack.asset_url())?;
    install_bytes(&root, pack, &bytes)
}

pub fn uninstall(pack: &Pack) -> Result<(), InstallError> {
    let _guard = WRITE_LOCK.try_lock().map_err(|_| InstallError::Busy)?;
    let target = root().join(pack.id);
    match fs::remove_dir_all(target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn download(url: &str) -> Result<Vec<u8>, InstallError> {
    let session = soup::Session::new();
    session.set_timeout(60);
    session.set_user_agent("MarkLeaf-Linux");
    let message =
        soup::Message::new("GET", url).map_err(|error| InstallError::Network(error.to_string()))?;
    let stream = session
        .send(&message, None::<&gio::Cancellable>)
        .map_err(|error| InstallError::Network(error.to_string()))?;
    let https = message
        .uri()
        .is_some_and(|uri| uri.scheme().as_str() == "https");
    if message.status() != soup::Status::Ok || !https {
        return Err(InstallError::Network(format!(
            "unexpected response {:?}",
            message.status()
        )));
    }
    let mut bytes = Vec::new();
    loop {
        let chunk = stream
            .read_bytes(128 * 1024, None::<&gio::Cancellable>)
            .map_err(|error| InstallError::Network(error.to_string()))?;
        if chunk.is_empty() {
            return Ok(bytes);
        }
        if bytes.len() + chunk.len() > MAX_ARCHIVE {
            return Err(InstallError::Network(
                "font archive exceeds the size limit".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
}

/// Verify the publisher's SHA-256 before parsing a byte of the archive.
/// Extract known entries to a sibling directory before replacing a partial pack.
pub fn install_bytes(root: &Path, pack: &Pack, bytes: &[u8]) -> Result<(), InstallError> {
    if !pack.installable() {
        return Err(InstallError::Unavailable);
    }
    if bytes.len() > MAX_ARCHIVE || format!("{:x}", Sha256::digest(bytes)) != pack.sha256 {
        return Err(InstallError::Checksum);
    }
    let archive = Archive::parse(bytes).map_err(|_| InstallError::Archive)?;
    let expected: Vec<_> = pack.files.iter().map(|file| file.name).collect();
    let license = pack.license.as_ref().and_then(|license| license.file_name);
    let (matches, license_index) = validate_entries(
        &expected,
        license,
        archive.entries.iter().map(|entry| entry.name.as_str()),
    )?;

    fs::create_dir_all(root)?;
    let stage = root.join(format!(".incoming-{}", gtk::glib::uuid_string_random()));
    fs::create_dir(&stage)?;
    let result = (|| {
        for file in pack.files {
            let data = archive.entries[matches[file.name]]
                .extract()
                .map_err(|_| InstallError::Archive)?;
            if names::postscript_name(&data).as_deref() != Some(file.postscript) {
                return Err(InstallError::Archive);
            }
            fs::write(stage.join(file.name), data)?;
        }
        if let Some(index) = license_index {
            let data = archive.entries[index]
                .extract()
                .map_err(|_| InstallError::Archive)?;
            if data.is_empty() {
                return Err(InstallError::Archive);
            }
            fs::write(stage.join(LICENSE_FILE), data)?;
        }
        let target = root.join(pack.id);
        if status_at(root, pack) == Status::Installed {
            return Ok(());
        }
        if !target.exists() {
            fs::rename(&stage, &target)?;
            return Ok(());
        }
        let backup = stage.with_extension("previous");
        fs::rename(&target, &backup)?;
        if let Err(error) = fs::rename(&stage, &target) {
            if let Err(restore) = fs::rename(&backup, &target) {
                log::warn!("[fonts] could not restore {}: {restore}", backup.display());
            }
            return Err(error.into());
        }
        let _ = fs::remove_dir_all(backup);
        Ok(())
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

/// Same-origin, catalog-indexed URLs keep font loading under the existing CSP.
pub fn css() -> String {
    let root = root();
    let mut css = String::new();
    for pack in PACKS
        .iter()
        .filter(|pack| status_at(&root, pack) == Status::Installed)
    {
        for (index, font) in pack.files.iter().enumerate() {
            let Some(face) = &font.face else { continue };
            for family in face.families {
                let escaped = family.replace('\\', "\\\\").replace('"', "\\\"");
                css.push_str(&format!(
                    "\n@font-face {{ font-family: \"{escaped}\"; src: url(\"{FONT_ROUTE}{}/{index}\"); font-weight: {}; font-style: {}; font-display: swap; }}",
                    pack.id, face.weight, face.style
                ));
            }
        }
    }
    css
}

/// Resolve only installed, catalogued font faces; the URL never supplies a file name.
pub fn installed_font_path(uri: &str) -> Option<PathBuf> {
    let (id, index) = uri.strip_prefix(FONT_ROUTE)?.split_once('/')?;
    let index = index.parse::<usize>().ok()?;
    let pack = PACKS.iter().find(|pack| pack.id == id)?;
    let file = pack.files.get(index)?;
    file.face.as_ref()?;
    let root = root();
    (status_at(&root, pack) == Status::Installed).then(|| root.join(id).join(file.name))
}

pub fn is_font_request(uri: &str) -> bool {
    uri.starts_with(FONT_ROUTE)
}

#[cfg(test)]
mod tests;
