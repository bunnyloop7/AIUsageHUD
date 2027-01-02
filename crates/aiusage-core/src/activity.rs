use crate::discover;
use crate::model::ProviderId;
use crate::providers::codex;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

const FILE_CAP: usize = 4096;
const DIR_CAP: usize = 16;

#[derive(Clone, Copy)]
enum Files {
    Any,
    Deepest(&'static str),
}

pub fn latest(provider: ProviderId) -> Option<i64> {
    match provider {
        ProviderId::Codex => newest(&codex::codex_home()?.join("sessions"), 3, ROLLOUTS),
        _ => latest_in(provider, &discover::home()?),
    }
}

pub fn latest_in(provider: ProviderId, home: &Path) -> Option<i64> {
    match provider {
        ProviderId::Claude => newest(&home.join(".claude").join("projects"), 1, ROLLOUTS),
        ProviderId::Codex => newest(&home.join(".codex").join("sessions"), 3, ROLLOUTS),
        ProviderId::Antigravity => fs::read_dir(home.join(".gemini"))
            .ok()?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("antigravity"))
            .take(DIR_CAP)
            .filter_map(|e| newest(&e.path().join("conversations"), 1, Files::Any))
            .max(),
        ProviderId::Kiro => newest(&home.join(".kiro").join("sessions"), 2, Files::Any),
        ProviderId::Opencode => None,
    }
}

pub fn file_time(path: &Path) -> Option<i64> {
    fs::metadata(path)
        .ok()
        .filter(fs::Metadata::is_file)
        .and_then(|m| modified_ms(&m))
}

pub(crate) fn modified_ms(meta: &fs::Metadata) -> Option<i64> {
    let at = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(at.as_millis()).ok()
}

const ROLLOUTS: Files = Files::Deepest("jsonl");

fn newest(dir: &Path, depth: u32, files: Files) -> Option<i64> {
    let mut best = None;
    let mut dirs = Vec::new();
    for entry in fs::read_dir(dir).ok()?.flatten().take(FILE_CAP) {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let Some(at) = modified_ms(&meta) else {
            continue;
        };
        if meta.is_dir() {
            if depth > 0 {
                dirs.push((at, entry.path()));
            }
        } else if match files {
            Files::Any => true,
            Files::Deepest(ext) => {
                depth == 0
                    && entry
                        .path()
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            }
        } {
            best = best.max(Some(at));
        }
    }
    dirs.sort_unstable_by(|a, b| b.cmp(a));
    for (_, sub) in dirs.into_iter().take(DIR_CAP) {
        best = best.max(newest(&sub, depth - 1, files));
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn touch(path: PathBuf, at_ms: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = File::create(&path).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(at_ms))
            .unwrap();
    }

    #[test]
    fn reads_only_modification_times_in_known_session_folders() {
        let home = std::env::temp_dir().join(format!(
            "aiusage-activity-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        for p in ProviderId::ALL {
            assert_eq!(latest_in(p, &home), None);
        }
        let projects = home.join(".claude").join("projects");
        touch(projects.join("a").join("one.jsonl"), 5_000);
        touch(projects.join("b").join("two.jsonl"), 9_000);
        touch(projects.join("b").join("notes.txt"), 99_000);
        touch(projects.join("top.jsonl"), 98_000);
        assert_eq!(latest_in(ProviderId::Claude, &home), Some(9_000));

        let day = home
            .join(".codex")
            .join("sessions")
            .join("2026")
            .join("12")
            .join("28");
        touch(day.join("rollout-x.jsonl"), 7_000);
        assert_eq!(latest_in(ProviderId::Codex, &home), Some(7_000));

        let gemini = home.join(".gemini");
        touch(
            gemini
                .join("antigravity")
                .join("conversations")
                .join("c.pb"),
            4_000,
        );
        touch(
            gemini
                .join("antigravity-beta")
                .join("conversations")
                .join("d.pb"),
            6_000,
        );
        touch(
            gemini.join("other").join("conversations").join("e.pb"),
            50_000,
        );
        assert_eq!(latest_in(ProviderId::Antigravity, &home), Some(6_000));

        touch(
            home.join(".kiro")
                .join("sessions")
                .join("s1")
                .join("log.json"),
            3_000,
        );
        touch(home.join(".kiro").join("sessions").join("s2.json"), 2_000);
        assert_eq!(latest_in(ProviderId::Kiro, &home), Some(3_000));
        touch(
            home.join(".kiro")
                .join("sessions")
                .join("workspace")
                .join("sess_1")
                .join("messages.jsonl"),
            8_000,
        );
        assert_eq!(latest_in(ProviderId::Kiro, &home), Some(8_000));
        assert_eq!(latest_in(ProviderId::Opencode, &home), None);
        let status = home.join("data").join("claude-statusline.json");
        assert_eq!(file_time(&status), None);
        touch(status.clone(), 11_000);
        assert_eq!(file_time(&status), Some(11_000));
        assert_eq!(file_time(&home.join("data")), None);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn the_newest_file_is_found_among_many() {
        let home = std::env::temp_dir().join(format!(
            "aiusage-activity-many-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_nanosecond()
        ));
        let cli = home.join(".kiro").join("sessions").join("cli");
        for i in 0..300u64 {
            touch(cli.join(format!("a{i:03}.json")), 1_000 + i);
        }
        touch(cli.join("zzz.json"), 50_000);
        assert_eq!(latest_in(ProviderId::Kiro, &home), Some(50_000));
        let _ = fs::remove_dir_all(&home);
    }
}
