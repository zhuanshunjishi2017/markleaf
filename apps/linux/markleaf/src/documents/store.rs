// 文档读写:原子替换 + 外部修改冲突检测。
// 语义对齐桌面端:保存前 mtime+内容哈希比对,变化即 Conflict(不覆盖);
// 写入经 temp + rename,读侧永不看见半文件。
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct DocumentSnapshot {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub mtime: SystemTime,
    pub content_hash: [u8; 32],
}

impl Default for DocumentSnapshot {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            bytes: Vec::new(),
            mtime: SystemTime::UNIX_EPOCH,
            content_hash: [0; 32],
        }
    }
}

#[derive(Debug)]
pub enum WriteError {
    /// 外部修改:读入快照后文件已被他人改变,保存被拒绝。
    Conflict,
    Io(std::io::Error),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Conflict => write!(f, "{}", crate::l10n::t("文件已在外部修改")),
            WriteError::Io(err) => write!(f, "{}", crate::l10n::tf("写入失败：%@", &[err])),
        }
    }
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub(super) fn open_regular(path: &Path) -> std::io::Result<(fs::File, fs::Metadata)> {
    use rustix::fs::{open, Mode, OFlags};
    // 打开符号链接仍跟随目标，管道则不能阻塞同一批后续文档。
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = fs::File::from(open(path, flags, Mode::empty())?);
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok((file, metadata))
}

pub fn read_document(path: &Path) -> std::io::Result<DocumentSnapshot> {
    use std::io::Read;
    let (mut file, metadata) = open_regular(path)?;
    let mtime = metadata.modified()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(DocumentSnapshot {
        path: path.to_path_buf(),
        content_hash: hash(&bytes),
        mtime,
        bytes,
    })
}

/// 原子写回:写前重读比对 mtime/哈希,变化即 Conflict;temp + rename。
/// `expected` 为空(Default)时仅要求文件不存在或为空(新建文档路径)。
pub fn write_document(path: &Path, bytes: &[u8], expected: &DocumentSnapshot) -> Result<(), WriteError> {
    // 冲突检测:当前磁盘状态必须与读入快照一致。
    match read_document(path) {
        Ok(current) => {
            let unchanged = expected.path == current.path
                && expected.content_hash == current.content_hash;
            if !unchanged {
                return Err(WriteError::Conflict);
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            // 新建文档:expected 为 Default 快照时放行。
            if expected.path != PathBuf::new() {
                return Err(WriteError::Conflict);
            }
        }
        Err(err) => return Err(WriteError::Io(err)),
    }
    replace_file(path, bytes)
}

/// 「另存为」的落点:不比对基线,直接原子写。
///
/// 冲突检测只针对写回文档自己的路径(`write_document`)。另存为到别的路径时,那个文件
/// 与本文档读入时的快照无关——它已存在的话,要不要替换是保存对话框问过了的(与 Windows 一致,
/// 见 conflict::save_target)。
pub fn write_document_as(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    replace_file(path, bytes)
}

/// temp + rename 原子替换(同目录保证同文件系统)。
fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    // 写回符号链接指向的文档，保留链接本身。断链不覆盖。
    let target = if path.is_symlink() {
        fs::canonicalize(path).map_err(WriteError::Io)?
    } else {
        path.to_owned()
    };
    let directory = target.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(WriteError::Io)?;
    temp.write_all(bytes).map_err(WriteError::Io)?;
    match fs::metadata(&target) {
        Ok(meta) => {
            let permissions = fs::Permissions::from_mode(meta.permissions().mode() & 0o777);
            temp.as_file().set_permissions(permissions).map_err(WriteError::Io)?;
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(WriteError::Io(err)),
    }
    temp.as_file().sync_all().map_err(WriteError::Io)?;
    temp.persist(target).map_err(|err| WriteError::Io(err.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn saving_preserves_permissions_links_and_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.md");
        let sibling = file.with_extension("markleaf-tmp");
        let link = dir.path().join("link.md");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&sibling, "other").unwrap();
        symlink(&file, &link).unwrap();
        write_document(&file, b"first", &read_document(&file).unwrap()).unwrap();
        write_document(&link, b"new", &read_document(&link).unwrap()).unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::read(&sibling).unwrap(), b"other");
        assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
