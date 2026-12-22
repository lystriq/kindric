//! The small JSON files of the app, next to the mailbox: read whole, written whole.

use std::fs;
use std::io;
use std::path::Path;

use kindric_core::files::write_atomic;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// No file yet means the default value; a file that does not parse is an error naming it.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| io::Error::other(format!("{}: {error}", path.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

/// Written in one go (`write_atomic`): a reader never sees half a file.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    write_atomic(path, &serde_json::to_string_pretty(value).map_err(io::Error::other)?)
}

/// Changes what `path` holds now, which another kindric window may have written since this one read
/// it, and gives back what it holds after.
pub fn change<T: Serialize + DeserializeOwned + Default>(path: &Path, change: impl FnOnce(&mut T)) -> io::Result<T> {
    let mut value = load(path)?;
    change(&mut value);
    save(path, &value)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kindric-store-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn a_saved_value_loads_back_and_leaves_no_temporary_file() {
        let root = scratch("round-trip");
        let path = root.join("kindric/list.json");
        save(&path, &vec!["b".to_string(), "a".to_string()]).unwrap();
        assert_eq!(load::<Vec<String>>(&path).unwrap(), ["b", "a"]);
        assert_eq!(fs::read_dir(root.join("kindric")).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_change_keeps_what_another_window_wrote() {
        let root = scratch("change");
        let path = root.join("list.json");
        save(&path, &vec!["theirs".to_string()]).unwrap();
        let after = change(&path, |list: &mut Vec<String>| list.push("ours".into())).unwrap();
        assert_eq!(after, ["theirs", "ours"]);
        assert_eq!(load::<Vec<String>>(&path).unwrap(), after);
        fs::write(&path, b"[{").unwrap();
        assert!(change(&path, |list: &mut Vec<String>| list.clear()).is_err(), "a broken file is not written over");
        assert_eq!(fs::read(&path).unwrap(), b"[{");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn no_file_means_the_default() {
        let root = scratch("missing");
        assert_eq!(load::<Vec<String>>(&root.join("list.json")).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_broken_file_is_an_error_naming_it() {
        let root = scratch("broken");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("list.json");
        fs::write(&path, b"[{").unwrap();
        let error = load::<Vec<String>>(&path).unwrap_err().to_string();
        assert!(error.contains("list.json"), "{error}");
        fs::remove_dir_all(root).unwrap();
    }
}
