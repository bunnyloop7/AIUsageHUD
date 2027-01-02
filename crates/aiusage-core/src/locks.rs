use crate::model::ProviderId;
use crate::store::write_atomic;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

pub const LOCKS_FILE: &str = "locks.json";
const LOCKS_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
}

impl Signature {
    pub fn of(path: &Path) -> Option<Signature> {
        let meta = fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(Signature {
            path: path.to_path_buf(),
            size: meta.len(),
            modified: i64::try_from(modified.as_millis()).ok()?,
        })
    }
}

#[derive(Serialize, Deserialize)]
struct LocksFile {
    version: u32,
    locks: BTreeMap<ProviderId, Signature>,
}

#[derive(Debug, Default)]
pub(crate) struct LockBook {
    file: Option<PathBuf>,
    held: BTreeMap<ProviderId, Signature>,
}

impl LockBook {
    pub(crate) fn load(file: PathBuf) -> LockBook {
        let held = fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<LocksFile>(&t).ok())
            .filter(|f| f.version == LOCKS_VERSION)
            .map(|f| f.locks)
            .unwrap_or_default();
        LockBook {
            file: Some(file),
            held,
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let body = LocksFile {
            version: LOCKS_VERSION,
            locks: self.held.clone(),
        };
        let written = serde_json::to_vec_pretty(&body)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                if let Some(dir) = file.parent() {
                    fs::create_dir_all(dir)?;
                }
                write_atomic(file, &bytes)
            });
        if let Err(e) = written {
            eprintln!("the safety lock could not be saved: {e}");
        }
    }

    pub(crate) fn holds(&self, provider: ProviderId) -> bool {
        self.held.contains_key(&provider)
    }

    pub(crate) fn outdated(&self, provider: ProviderId, program: &Path) -> bool {
        self.held
            .get(&provider)
            .is_some_and(|sig| Signature::of(program).as_ref() != Some(sig))
    }

    pub(crate) fn check(&mut self, provider: ProviderId, program: &Path) -> bool {
        if !self.holds(provider) {
            return false;
        }
        if self.outdated(provider, program) {
            self.release(provider);
            return false;
        }
        true
    }

    pub(crate) fn engage(&mut self, provider: ProviderId, program: &Path) {
        let Some(sig) = Signature::of(program) else {
            return;
        };
        if self.held.get(&provider) != Some(&sig) {
            self.held.insert(provider, sig);
            self.save();
        }
    }

    pub(crate) fn release(&mut self, provider: ProviderId) {
        if self.held.remove(&provider).is_some() {
            self.save();
        }
    }
}

static BOOK: Mutex<LockBook> = Mutex::new(LockBook {
    file: None,
    held: BTreeMap::new(),
});

pub(crate) fn with<T>(f: impl FnOnce(&mut LockBook) -> T) -> T {
    f(&mut BOOK.lock().unwrap_or_else(PoisonError::into_inner))
}

pub fn persist_locks(file: PathBuf) {
    with(|book| *book = LockBook::load(file));
}

pub fn is_locked(provider: ProviderId) -> bool {
    with(|book| book.holds(provider))
}

pub fn lock_outdated(provider: ProviderId, program: &Path) -> bool {
    with(|book| book.outdated(provider, program))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{remove, scratch};

    #[test]
    fn locks_survive_a_restart_and_follow_the_program() {
        let store = scratch("locks");
        fs::create_dir_all(store.dir()).unwrap();
        let program = store.path("tool.exe");
        fs::write(&program, b"v1").unwrap();
        let file = store.path(LOCKS_FILE);

        let mut book = LockBook::load(file.clone());
        assert!(!book.check(ProviderId::Kiro, &program));
        book.engage(ProviderId::Kiro, &program);
        assert!(book.check(ProviderId::Kiro, &program));

        let mut again = LockBook::load(file.clone());
        assert!(again.holds(ProviderId::Kiro));
        assert!(!again.holds(ProviderId::Claude));
        assert!(again.check(ProviderId::Kiro, &program));

        fs::write(&program, b"version 2").unwrap();
        assert!(again.outdated(ProviderId::Kiro, &program));
        assert!(!again.check(ProviderId::Kiro, &program));
        assert!(!LockBook::load(file.clone()).holds(ProviderId::Kiro));

        again.engage(ProviderId::Claude, &program);
        again.release(ProviderId::Claude);
        assert!(!LockBook::load(file).holds(ProviderId::Claude));
        remove(&store);
    }
}
