//! Compare and change an exclusively held file, keeping a recovery copy first.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::GENERIC_READ,
    Storage::FileSystem::{
        DELETE, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, GetFinalPathNameByHandleW,
        SetFileInformationByHandle,
    },
};

use crate::preview::EDIT_LIMIT;

fn normalized(path: &Path) -> String {
    crate::runtime::display_path(path).to_lowercase()
}

fn check_location(file: &fs::File, path: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    if file.metadata()?.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("Cannot change a linked file or directory"));
    }
    let mut name = vec![0u16; 32768];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            name.as_mut_ptr(),
            name.len() as u32,
            0,
        )
    };
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize >= name.len()
        || normalized(Path::new(&String::from_utf16_lossy(
            &name[..length as usize],
        ))) != normalized(path)
    {
        return Err(io::Error::other(
            "The file location changed. Reopen it before saving.",
        ));
    }
    Ok(())
}

fn recovery(path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    let base = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::other("Windows application data is unavailable"))?;
    let directory = PathBuf::from(base).join("Kestrel/Native Preview/recovery");
    fs::create_dir_all(&directory)?;
    let identity: Vec<_> = path
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect();
    let key = format!("{:x}", Sha256::digest(identity));
    let backup = directory.join(format!("{key}.bak"));
    crate::runtime::replace_file(&backup, bytes)?;
    crate::runtime::replace_file(
        &directory.join(format!("{key}.json")),
        &serde_json::to_vec(&serde_json::json!({
            "path": path.to_string_lossy(),
            "pathUtf16": path.as_os_str().encode_wide().collect::<Vec<_>>()
        }))?,
    )?;
    // Keep the newest recovery copies within the existing disk budget.
    let mut entries: Vec<_> = fs::read_dir(&directory)?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "bak")
        })
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    entries.sort_by_key(|(modified, _)| *modified);
    let mut retained = 1;
    let mut retained_bytes = bytes.len() as u64;
    for (_, old) in entries.into_iter().rev().filter(|(_, old)| old != &backup) {
        let size = old.metadata().map_or(0, |metadata| metadata.len());
        if retained == 100 || retained_bytes + size > 200 * 1024 * 1024 {
            let _ = fs::remove_file(&old);
            let _ = fs::remove_file(old.with_extension("json"));
        } else {
            retained += 1;
            retained_bytes += size;
        }
    }
    Ok(backup)
}

pub(crate) fn change(
    path: &Path,
    expected: Option<&[u8]>,
    replacement: Option<&[u8]>,
) -> io::Result<()> {
    if !path.is_absolute() || replacement.is_some_and(|bytes| bytes.len() as u64 > EDIT_LIMIT) {
        return Err(io::Error::other(
            "Choose an absolute text-file path and keep the file within 8 MiB.",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Choose a file inside a directory"))?;
    // Deny directory renames while checking/creating/changing the child.
    let directory = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(parent)?;
    check_location(&directory, parent)?;
    if expected.is_none() {
        let bytes = replacement.ok_or_else(|| io::Error::other("There is no file to remove"))?;
        // No replace-if-present: a concurrent new file must win.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(path)?;
        file.write_all(bytes)?;
        return file.sync_all();
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if replacement.is_none() {
        options.access_mode(GENERIC_READ | DELETE);
    }
    let mut file = options.open(path)?;
    check_location(&file, path)?;
    let handle = file.as_raw_handle();
    let mut current = Vec::new();
    (&mut file).take(EDIT_LIMIT + 1).read_to_end(&mut current)?;
    if Some(current.as_slice()) != expected {
        return Err(io::Error::other(
            "The file changed on disk. Refresh before changing it.",
        ));
    }
    let backup = recovery(path, &current)?;
    let result = if let Some(bytes) = replacement {
        file.seek(SeekFrom::Start(0))
            .and_then(|_| file.write_all(bytes))
            .and_then(|_| file.set_len(bytes.len() as u64))
            .and_then(|_| file.sync_all())
    } else {
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        if unsafe {
            SetFileInformationByHandle(
                handle,
                FileDispositionInfo,
                &disposition as *const _ as *const _,
                std::mem::size_of_val(&disposition) as u32,
            )
        } == 0
        {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    result.map_err(|error| {
        io::Error::other(format!(
            "{error}. Previous contents are recoverable at {}",
            backup.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guarded_changes_refuse_stale_writes_and_keep_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("file.txt");
        fs::write(&path, "first").unwrap();
        let writer = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(change(&path, Some(b"first"), Some(b"blocked")).is_err());
        drop(writer);
        assert!(change(&path, Some(b"stale"), Some(b"lost")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"first");
        change(&path, Some(b"first"), Some(b"second")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert!(change(&path, None, Some(b"overwrite")).is_err());
        change(&path, Some(b"second"), None).unwrap();
        assert!(!path.exists());
    }
}
