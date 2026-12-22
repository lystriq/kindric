//! JSON files of the flows folder: written to a temporary file first and then renamed, so that a
//! crash never leaves half a file, and read with errors that name the file.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;

pub(crate) fn failed(action: &str, path: &Path, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("cannot {action} {}: {error}", path.display()),
    )
}

/// The `.json` files of `dir`; none when it does not exist yet.
pub(crate) fn json_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed("read", dir, error)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let file = entry.map_err(|error| failed("read", dir, error))?.path();
        if file.extension().and_then(|extension| extension.to_str()) == Some("json") {
            files.push(file);
        }
    }
    files.sort();
    Ok(files)
}

pub(crate) fn read_json<T: DeserializeOwned>(file: &Path, what: &str) -> io::Result<T> {
    let text = fs::read_to_string(file).map_err(|error| failed("read", file, error))?;
    serde_json::from_str(&text).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is not {what}: {error}", file.display()),
        )
    })
}

/// Tells apart the temporary files of one process, which may write the same file twice at once.
static WRITES: AtomicU64 = AtomicU64::new(0);

/// The text reaches the disk before the rename: a machine that freezes right after leaves no
/// empty file.
pub(crate) fn write_json<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    let dir = file
        .parent()
        .ok_or_else(|| io::Error::other(format!("{} has no folder", file.display())))?;
    fs::create_dir_all(dir).map_err(|error| failed("create", dir, error))?;
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let write = WRITES.fetch_add(1, Ordering::Relaxed);
    let temporary = dir.join(format!(".{name}.{}-{write}.tmp", std::process::id()));
    let written = fs::File::create(&temporary)
        .and_then(|mut opened| opened.write_all(text.as_bytes()).and_then(|()| opened.sync_all()))
        .map_err(|error| failed("write", &temporary, error))
        .and_then(|()| {
            fs::rename(&temporary, file).map_err(|error| failed("write", file, error))
        });
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

pub(crate) fn remove(file: &Path) -> io::Result<()> {
    fs::remove_file(file).map_err(|error| failed("remove", file, error))
}
