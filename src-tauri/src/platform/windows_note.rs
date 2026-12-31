//! Read one local project file without following directory junctions or cloud placeholders.
use std::{
    fs::{File, OpenOptions},
    io::{self, ErrorKind},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ, GetDriveTypeW,
    },
    System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
};

pub(super) fn open(path: &Path) -> io::Result<File> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(ErrorKind::InvalidInput.into());
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return Err(ErrorKind::InvalidInput.into());
    };
    if parts.next() != Some(Component::RootDir) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a live, NUL-terminated UTF-16 drive root.
    let drive = unsafe { GetDriveTypeW(root.as_ptr()) };
    if !matches!(drive, DRIVE_FIXED | DRIVE_REMOVABLE) {
        return Err(ErrorKind::PermissionDenied.into());
    }

    // Use the verbatim namespace to keep normal components literal. Hold the checked
    // directories without write/delete sharing until we have the final file handle.
    let mut current = PathBuf::from(format!(r"\\?\{}:\", char::from(letter)));
    let mut parents = Vec::new();
    let mut parts = parts.peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(ErrorKind::InvalidInput.into());
        };
        if name
            .as_encoded_bytes()
            .iter()
            .any(|b| matches!(b, b':' | b'/' | b'\\'))
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        current.push(name);
        let mut options = OpenOptions::new();
        let mut flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
        let leaf = parts.peek().is_none();
        if leaf {
            options.read(true);
        } else {
            options.access_mode(FILE_READ_ATTRIBUTES);
            flags |= FILE_FLAG_BACKUP_SEMANTICS;
        }
        let file = options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(flags)
            .open(&current)?;
        let meta = file.metadata()?;
        if meta.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        if leaf && meta.is_file() {
            return Ok(file);
        }
        if leaf || !meta.is_dir() {
            return Err(ErrorKind::InvalidInput.into());
        }
        parents.push(file);
    }
    Err(ErrorKind::InvalidInput.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    fn accepts_local_note_but_rejects_a_redirected_parent_on_refresh() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let vault = dir.join("vault");
        let moved = dir.join("moved");
        fs::create_dir_all(&vault).unwrap();
        let note = vault.join("Plan.md");
        fs::write(&note, "Plan").unwrap();
        assert_eq!(super::super::read_note(&note, 4).unwrap(), "Plan");
        assert!(super::super::read_note(&note, 3).is_err());
        fs::rename(&vault, &moved).unwrap();
        assert!(
            Command::new("cmd.exe")
                .args(["/D", "/C", "mklink", "/J", "vault", "moved"])
                .current_dir(&dir)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(fs::read_to_string(&note).unwrap(), "Plan");
        assert!(open(&note).is_err());
        fs::remove_dir(&vault).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
