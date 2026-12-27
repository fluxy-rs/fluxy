use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{Registry, reload};

use crate::Error;

/// Newest log file name; the rotating appender appends a date to it.
pub const LOG_PREFIX: &str = "fluxy";

/// How many daily files are kept.
///
/// Nothing else prunes this directory, and the app writes a line for every
/// received message (length only, never its text) and the outcome of every
/// transfer at info, with the per-transfer steps at debug: without a cap an
/// install that is never looked at grows a file a day until the disk decides.
pub const LOG_RETENTION: usize = 5;

/// Debug logging is for Fluxy's own modules; a bare `debug` also turns on
/// quinn's, rustls's, and tokio's internals and drowns the useful lines.
const DEBUG_FILTER: &str = "info,fluxy=debug,fluxy_net=debug,fluxy_app=debug,fluxy_core=debug,fluxy_proto=debug,fluxy_cli=debug";

/// Keeps the non-blocking writer's worker alive for the process lifetime.
///
/// Dropping the guard stops the writer thread and the last lines are lost, so it
/// is leaked deliberately: the log must outlive every runtime it describes.
static GUARD: std::sync::OnceLock<tracing_appender::non_blocking::WorkerGuard> =
    std::sync::OnceLock::new();

/// Where the file appender writes; set once at startup.
static LOG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The filter layer's handle, so the settings switch can change the level
/// without restarting the process.
static FILTER: std::sync::OnceLock<reload::Handle<EnvFilter, Registry>> =
    std::sync::OnceLock::new();

/// The filter selected by FLUXY_LOG/RUST_LOG at startup. Turning debug off
/// restores this instead of clobbering the operator's environment choice with
/// a hard-coded "info".
static INITIAL_FILTER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn init(log_dir: &Path, debug: bool) -> Result<(), Error> {
    let _ = LOG_DIR.set(log_dir.to_path_buf());
    // FLUXY_LOG first: RUST_LOG is the convention, but a packaged app is
    // started from Explorer or a phone launcher, where neither is set. This
    // gives support a way to ask for debug output without a rebuild.
    // Without either, the persisted settings switch decides; a reload through
    // set_debug overrides whatever the environment asked for.
    let env_filter = EnvFilter::try_from_env("FLUXY_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .ok();
    let filter = env_filter
        .clone()
        .unwrap_or_else(|| EnvFilter::new(if debug { DEBUG_FILTER } else { "info" }));
    // Restore only the environment-derived baseline when the switch is turned
    // off; never persist the debug expansion itself as the baseline.
    let _ = INITIAL_FILTER.set(
        env_filter
            .map(|filter| filter.to_string())
            .unwrap_or_else(|| "info".to_string()),
    );
    let (filter, handle) = reload::Layer::new(filter);
    let _ = FILTER.set(handle);

    // Always mirror to stderr (that is what `tauri dev` and logcat show), and
    // additionally keep a daily file so a release build - where nothing is
    // attached to the process - can still be inspected from the settings page.
    //
    // A data directory that cannot be written (read-only share, full disk,
    // storage permission revoked) must not stop the app from starting: the
    // log is a diagnostic, not a precondition for running.
    let file = std::fs::create_dir_all(log_dir).ok().and_then(|()| {
        tracing_appender::rolling::RollingFileAppender::builder()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix(format!("{LOG_PREFIX}.log"))
            .max_log_files(LOG_RETENTION)
            .build(log_dir)
            .ok()
    });
    if file.is_none() {
        eprintln!("fluxy: the log file is unavailable; writing to stderr only");
    }
    let (file, guard) = file.map(tracing_appender::non_blocking).unzip();
    if let Some(guard) = guard {
        let _ = GUARD.set(guard);
    }

    // The same writer feeds stderr and the file, so ANSI colour has to go:
    // escape codes are noise in logcat and unreadable in the settings panel.
    let fmt = tracing_subscriber::fmt::layer()
        .with_target(false)
        .with_ansi(false);
    let _ = match file {
        Some(file) => tracing_subscriber::registry()
            .with(filter)
            .with(fmt.with_writer(std::io::stderr.and(file)))
            .try_init(),
        None => tracing_subscriber::registry()
            .with(filter)
            .with(fmt.with_writer(std::io::stderr))
            .try_init(),
    };

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        log_dir = %log_dir.display(),
        "fluxy starting"
    );
    Ok(())
}

/// Switch between the info and debug levels at runtime.
///
/// The environment filter still decides the *initial* level; this is the
/// settings toggle taking over afterwards, which is the only way to get debug
/// output on Android, where no environment variable can be set.
pub fn set_debug(enabled: bool) -> Result<(), std::io::Error> {
    let handle = FILTER
        .get()
        .ok_or_else(|| std::io::Error::other("the logger is not initialised"))?;
    let next = if enabled {
        DEBUG_FILTER.to_string()
    } else {
        INITIAL_FILTER
            .get()
            .cloned()
            .unwrap_or_else(|| "info".to_string())
    };
    handle
        .reload(EnvFilter::new(next))
        .map_err(|error| std::io::Error::other(error.to_string()))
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
    fn the_debug_filter_targets_fluxy_modules_only() {
        let filter = EnvFilter::new(DEBUG_FILTER);
        let rendered = filter.to_string();
        assert!(rendered.contains("fluxy_net=debug"), "{rendered}");
        assert!(!rendered.starts_with("debug,"), "{rendered}");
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
