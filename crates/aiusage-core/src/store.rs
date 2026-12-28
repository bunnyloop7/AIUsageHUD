use crate::discover;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use std::{env, process, thread};

pub const DATA_DIR_ENV: &str = "AIUSAGEHUD_DATA_DIR";
const APP_DIR: &str = "com.aiusagehud.desktop";
const TEMP_SUFFIX: &str = ".tmp";
const RETRY_MS: [u64; 3] = [25, 50, 100];

pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os(DATA_DIR_ENV).filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    platform_dir().map(|d| d.join(APP_DIR))
}

#[cfg(windows)]
fn platform_dir() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| discover::home().map(|h| h.join("AppData").join("Local")))
}

#[cfg(not(windows))]
fn platform_dir() -> Option<PathBuf> {
    discover::home().map(|h| h.join("Library").join("Application Support"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    pub fn open_default() -> Option<Store> {
        data_dir().map(Store::new)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn read(&self, name: &str) -> io::Result<Option<String>> {
        match fs::read_to_string(self.path(name)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        write_atomic(&self.path(name), bytes)
    }

    pub fn clean_temp(&self) {
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.')
                && name.ends_with(TEMP_SUFFIX)
                && entry.file_type().is_ok_and(|t| t.is_file())
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let temp = dir.join(format!(
        ".{}.{}-{}{TEMP_SUFFIX}",
        name.to_string_lossy(),
        process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = File::create(&temp)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.flush()?;
            f.sync_all()
        })
        .and_then(|()| replace(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut delays = RETRY_MS.iter();
    loop {
        match fs::rename(from, to) {
            Err(e) if busy(&e) => match delays.next() {
                Some(&ms) => thread::sleep(Duration::from_millis(ms)),
                None => return Err(e),
            },
            other => return other,
        }
    }
}

fn busy(err: &io::Error) -> bool {
    cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn scratch(name: &str) -> Store {
        let dir = env::temp_dir().join(format!(
            "aiusage-store-{}-{name}-{}",
            process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        Store::new(dir)
    }

    pub(crate) fn remove(store: &Store) {
        let _ = fs::remove_dir_all(store.dir());
    }

    fn listing(store: &Store) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(store.dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writes_replace_atomically_and_leave_no_temp_files() {
        let store = scratch("atomic");
        assert_eq!(store.read("a.json").unwrap(), None);
        store.write("a.json", b"one").unwrap();
        store.write("a.json", b"two").unwrap();
        assert_eq!(store.read("a.json").unwrap().as_deref(), Some("two"));
        assert_eq!(listing(&store), ["a.json"]);
        fs::write(store.path(".a.json.1-1.tmp"), b"left over").unwrap();
        store.clean_temp();
        assert_eq!(listing(&store), ["a.json"]);
        remove(&store);
    }

    #[test]
    fn data_dir_follows_the_override() {
        let dir = data_dir().unwrap();
        match env::var_os(DATA_DIR_ENV).filter(|d| !d.is_empty()) {
            Some(custom) => assert_eq!(dir, PathBuf::from(custom)),
            None => {
                assert!(dir.ends_with(APP_DIR));
                if cfg!(target_os = "macos") {
                    assert!(dir.ends_with("Library/Application Support/com.aiusagehud.desktop"));
                }
                if cfg!(windows) {
                    let local = env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty());
                    if let Some(local) = local {
                        assert_eq!(dir, PathBuf::from(local).join("com.aiusagehud.desktop"));
                    }
                }
            }
        }
    }

    #[test]
    fn data_folder_is_the_bundle_identifier_folder() {
        let conf: serde_json::Value = serde_json::from_str(include_str!(
            "../../../apps/desktop/src-tauri/tauri.conf.json"
        ))
        .unwrap();
        assert_eq!(conf["identifier"], APP_DIR);
    }

    #[cfg(windows)]
    #[test]
    fn a_reader_without_delete_sharing_is_retried_then_reported() {
        use std::os::windows::fs::OpenOptionsExt;
        let store = scratch("shared");
        store.write("s.json", b"old").unwrap();
        let open = || {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(store.path("s.json"))
                .unwrap()
        };
        let held = open();
        let err = store.write("s.json", b"new").unwrap_err();
        assert!(busy(&err), "{err:?}");
        assert_eq!(store.read("s.json").unwrap().as_deref(), Some("old"));
        assert_eq!(listing(&store), ["s.json"]);
        drop(held);

        let held = open();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            drop(held);
        });
        store.write("s.json", b"new").unwrap();
        release.join().unwrap();
        assert_eq!(store.read("s.json").unwrap().as_deref(), Some("new"));
        remove(&store);
    }
}
