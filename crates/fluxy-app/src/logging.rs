use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;

use crate::Error;

/// Newest log file name; the rotating appender appends a date to it.
pub const LOG_PREFIX: &str = "fluxy";

/// Keeps the non-blocking writer's worker alive for the process lifetime.
///
/// Dropping the guard stops the writer thread and the last lines are lost, so it
/// is leaked deliberately: the log must outlive every runtime it describes.
static GUARD: std::sync::OnceLock<tracing_appender::non_blocking::WorkerGuard> =
    std::sync::OnceLock::new();

/// Where the file appender writes; set once at startup.
static LOG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn init(log_dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(log_dir)?;
    let _ = LOG_DIR.set(log_dir.to_path_buf());
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    // Always mirror to stderr (that is what `tauri dev` and logcat show), and
    // additionally keep a daily file so a release build - where nothing is
    // attached to the process - can still be inspected from the settings page.
    let file = tracing_appender::rolling::daily(log_dir, format!("{LOG_PREFIX}.log"));
    let (file, guard) = tracing_appender::non_blocking(file);
    let _ = GUARD.set(guard);

    // The same writer feeds stderr and the file, so ANSI colour has to go:
    // escape codes are noise in logcat and unreadable in the settings panel.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_ansi(false)
        .with_writer(std::io::stderr.and(file))
        .try_init();

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        log_dir = %log_dir.display(),
        "fluxy starting"
    );
    Ok(())
}

/// Newest log file in `log_dir`, if any.
pub fn newest_file(log_dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(log_dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(LOG_PREFIX))
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .max_by_key(|path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
        })
}

/// Last `limit` lines of the log written by this process's appender.
pub fn tail_recent(limit: usize) -> Result<Vec<String>, Error> {
    match LOG_DIR.get() {
        Some(dir) => tail(dir, limit),
        None => Ok(Vec::new()),
    }
}

/// Last `limit` lines of the newest log file, oldest first.
pub fn tail(log_dir: &Path, limit: usize) -> Result<Vec<String>, Error> {
    let Some(path) = newest_file(log_dir) else {
        return Ok(Vec::new());
    };
    tail_file(&path, limit)
}

/// Read the end of one file, one block at a time.
///
/// The settings panel asks for 400 lines out of a file this app can grow to
/// tens of megabytes in a day. Reading it whole allocated the entire log and
/// indexed every line just to throw all but the last few away.
fn tail_file(path: &Path, limit: usize) -> Result<Vec<String>, Error> {
    const BLOCK: u64 = 64 * 1024;
    const NEWLINE: u8 = 10;
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut file = std::fs::File::open(path)?;
    let mut end = file.metadata()?.len();
    let mut bytes: Vec<u8> = Vec::new();
    let mut newlines = 0usize;
    while end > 0 && newlines <= limit {
        let start = end.saturating_sub(BLOCK);
        let mut chunk = vec![0u8; (end - start) as usize];
        file.seek(std::io::SeekFrom::Start(start))?;
        file.read_exact(&mut chunk)?;
        newlines += chunk.iter().filter(|byte| **byte == NEWLINE).count();
        // Prepending one block is cheap at this size; the loop stops as soon
        // as it has one line more than asked for.
        chunk.extend_from_slice(&bytes);
        bytes = chunk;
        end = start;
    }
    // A block boundary can land inside a character; a replacement character in
    // a truncated log line is a better answer than a failed read.
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(limit);
    Ok(lines[start..]
        .iter()
        .map(|line| (*line).to_string())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn log_file(dir: &Path, lines: impl IntoIterator<Item = String>) -> PathBuf {
        let path = dir.join("fluxy.log");
        let mut file = std::fs::File::create(&path).expect("create log");
        for line in lines {
            writeln!(file, "{line}").expect("write line");
        }
        path
    }

    #[test]
    fn tail_returns_the_last_lines_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        log_file(dir.path(), ["one".into(), "two".into(), "three".into()]);
        assert_eq!(tail(dir.path(), 2).unwrap(), vec!["two", "three"]);
        assert_eq!(tail(dir.path(), 99).unwrap(), vec!["one", "two", "three"]);
        assert!(tail(dir.path(), 0).unwrap().is_empty());
    }

    #[test]
    fn tail_reads_across_several_blocks() {
        let dir = tempfile::tempdir().unwrap();
        // Well past the 64 KiB block size, so the reader has to walk backwards.
        log_file(
            dir.path(),
            (0..20_000).map(|index| format!("line {index} {}", "x".repeat(24))),
        );
        let lines = tail(dir.path(), 3).unwrap();
        assert_eq!(lines.len(), 3);
        assert!(lines[2].starts_with("line 19999 "), "got {}", lines[2]);
        assert!(lines[0].starts_with("line 19997 "), "got {}", lines[0]);
    }

    #[test]
    fn tail_of_an_empty_directory_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(tail(dir.path(), 10).unwrap().is_empty());
    }
}
