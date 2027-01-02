//! Local false-positive reports for clipboard sensitivity classification.
//!
//! A false positive can only be identified by the person who sees the masked
//! preview. We therefore never log every detection: a report is written only
//! when the user explicitly asks for it. The file is local, bounded, and never
//! uploaded automatically; the settings page tells the user to review it before
//! attaching it to an issue.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fluxy_sensitive::{CustomRule, classify_with_options};
use serde_json::json;

use crate::clipboard::ShareProvenance;
use crate::contract::{ClipboardReportInfo, ClipboardShareView, IpcError};

/// File name inside the application data directory. Kept out of the rotating
/// log directory: this is user evidence, not a log stream.
pub const REPORT_FILE_NAME: &str = "clipboard-sensitivity-reports.jsonl";
/// Hard cap on the local report file. Reaching it returns an error asking the
/// user to clear the file; nothing is silently dropped or rotated.
pub const MAX_REPORT_BYTES: u64 = 1024 * 1024;
/// Hard cap on report entries, whichever limit is reached first.
pub const MAX_REPORT_COUNT: usize = 500;

pub fn report_path(data_dir: &Path) -> PathBuf {
    data_dir.join(REPORT_FILE_NAME)
}

/// Open (creating if needed) the report file for append with owner-only
/// permissions on Unix. The file may contain raw clipboard previews, so it
/// must not be readable by other local accounts even if the process umask
/// would normally make a new file group/world readable. An existing file with
/// looser permissions is tightened before new content is written.
fn open_report_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

fn report_unavailable(message: impl Into<String>) -> IpcError {
    IpcError {
        code: "clipboard_report_failed".into(),
        code_number: 4306,
        message: message.into(),
        retryable: true,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn count_reports(path: &Path) -> usize {
    fs::read_to_string(path)
        .map(|contents| {
            contents
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count()
        })
        .unwrap_or(0)
}

pub fn report_info(data_dir: &Path) -> ClipboardReportInfo {
    let path = report_path(data_dir);
    ClipboardReportInfo {
        path: path.display().to_string(),
        count: count_reports(&path),
    }
}

/// Build the JSON record for one share.
///
/// The record contains what the user saw and what is still available in memory:
/// the masked preview, the raw preview when one exists, and the spans found by
/// classifying that raw preview. Full clipboard text is not stored by the state
/// layer, so the bounded preview is the sample. The caller appends it only for
/// an explicit report action.
fn record(
    share: &ClipboardShareView,
    provenance: ShareProvenance,
    rules: &[CustomRule],
    high_entropy: bool,
) -> serde_json::Value {
    let (sample, text) = match share.raw_preview.as_deref() {
        Some(raw) => (raw, Some(raw)),
        None => (share.preview.as_str(), None),
    };
    let report = classify_with_options(sample, rules, false, high_entropy);
    let spans: Vec<serde_json::Value> = report
        .spans
        .iter()
        .map(|span| {
            json!({
                "start": span.start,
                "end": span.end,
                "kind": span.kind,
            })
        })
        .collect();
    json!({
        "schema": 2,
        "at_ms": now_ms(),
        "app_version": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "source_mark": provenance.source_mark.report_name(),
        "manual_mark": provenance.manual_mark,
        "offer_id": share.offer_id,
        "direction": share.direction,
        "state": share.state,
        "sensitivity": share.sensitivity,
        "sensitivity_kinds": share.sensitivity_kinds,
        "content_redacted": share.content_redacted,
        "preview": share.preview,
        "raw_preview": share.raw_preview,
        "text": text,
        "spans": spans,
        "note": "User-reported false positive; review for sensitive data before attaching to an issue.",
    })
}

/// Append one user-reported false positive and return the updated file info.
pub fn append_report(
    data_dir: &Path,
    share: &ClipboardShareView,
    provenance: ShareProvenance,
    rules: &[CustomRule],
    high_entropy: bool,
) -> Result<ClipboardReportInfo, IpcError> {
    fs::create_dir_all(data_dir).map_err(|error| {
        report_unavailable(format!("cannot create the data directory: {error}"))
    })?;
    let path = report_path(data_dir);
    let mut line = serde_json::to_string(&record(share, provenance, rules, high_entropy)).map_err(
        |error| report_unavailable(format!("cannot encode the false-positive report: {error}")),
    )?;
    line.push('\n');
    let count = count_reports(&path);
    let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    // Check the size the file would have after this append, not the size
    // before it, so a file just below the cap cannot overshoot it.
    if count >= MAX_REPORT_COUNT || size.saturating_add(line.len() as u64) > MAX_REPORT_BYTES {
        return Err(IpcError {
            code: "clipboard_report_full".into(),
            code_number: 4306,
            message: "the false-positive report file is full; open it, review it, and clear it before reporting more"
                .into(),
            retryable: false,
        });
    }
    let mut file = open_report_file(&path)
        .map_err(|error| report_unavailable(format!("cannot open the report file: {error}")))?;
    file.write_all(line.as_bytes())
        .map_err(|error| report_unavailable(format!("cannot write the report file: {error}")))?;
    Ok(ClipboardReportInfo {
        path: path.display().to_string(),
        count: count + 1,
    })
}

/// Remove every stored report. User-initiated from settings.
pub fn clear_reports(data_dir: &Path) -> Result<ClipboardReportInfo, IpcError> {
    let path = report_path(data_dir);
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(report_unavailable(format!(
                "cannot clear the report file: {error}"
            )));
        }
    }
    Ok(report_info(data_dir))
}

/// Create the (possibly empty) report file so the editor always opens
/// something, and return its path.
pub fn ensure_report_file(data_dir: &Path) -> Result<PathBuf, IpcError> {
    fs::create_dir_all(data_dir).map_err(|error| {
        report_unavailable(format!("cannot create the data directory: {error}"))
    })?;
    let path = report_path(data_dir);
    open_report_file(&path)
        .map_err(|error| report_unavailable(format!("cannot create the report file: {error}")))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{
        ClipboardDirection, ClipboardSensitivity, ClipboardSensitivityKind, ClipboardShareState,
    };

    fn share(raw: Option<&str>, preview: &str) -> ClipboardShareView {
        ClipboardShareView {
            offer_id: "0193a000-0000-7000-8000-000000000001".into(),
            device_id: "0193a000-0000-7000-8000-000000000002".into(),
            direction: ClipboardDirection::Received,
            state: ClipboardShareState::Offered,
            preview: preview.into(),
            raw_preview: raw.map(str::to_string),
            sensitivity: ClipboardSensitivity::Secret,
            sensitivity_kinds: vec![ClipboardSensitivityKind::ApiKey],
            content_redacted: false,
            size_bytes: 48,
            created_at_ms: 1,
            expires_at_ms: 2,
            error_code: None,
            error_message: None,
        }
    }

    #[test]
    fn a_report_appends_json_lines_and_counts_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = report_path(dir.path());
        let first = share(Some("key=sk-••••••Xy9z"), "key=sk-••••••Xy9z");
        let provenance = ShareProvenance {
            source_mark: crate::clipboard_source::ClipboardSourceMark::KdePasswordManagerHint,
            manual_mark: Some(crate::contract::ClipboardManualMark::Sensitive),
        };
        let info = append_report(dir.path(), &first, provenance, &[], false).unwrap();
        assert_eq!(info.count, 1);
        assert_eq!(info.path, path.display().to_string());

        let second = share(None, "[••••••••]");
        let info =
            append_report(dir.path(), &second, ShareProvenance::default(), &[], false).unwrap();
        assert_eq!(info.count, 2);

        let contents = fs::read_to_string(&path).unwrap();
        let lines: Vec<serde_json::Value> = contents
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["schema"], 2);
        assert_eq!(lines[0]["app_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(lines[0]["direction"], "received");
        assert_eq!(
            lines[0]["source_mark"],
            provenance.source_mark.report_name().unwrap()
        );
        assert_eq!(lines[0]["manual_mark"], "sensitive");
        assert_eq!(lines[1]["source_mark"], serde_json::Value::Null);
        assert_eq!(lines[1]["manual_mark"], serde_json::Value::Null);
        assert_eq!(lines[0]["sensitivity"], "secret");
        assert_eq!(lines[0]["content_redacted"], false);
        assert_eq!(lines[1]["raw_preview"], serde_json::Value::Null);
        assert_eq!(lines[1]["text"], serde_json::Value::Null);
        assert_eq!(lines[1]["content_redacted"], false);
        assert!(lines[0].get("offer_id").is_some());
    }

    #[test]
    fn report_info_without_a_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let info = report_info(dir.path());
        assert_eq!(info.count, 0);
        assert_eq!(info.path, report_path(dir.path()).display().to_string());
    }

    #[test]
    fn a_full_report_file_refuses_more_without_truncating() {
        let dir = tempfile::tempdir().unwrap();
        let path = report_path(dir.path());
        fs::write(&path, "x".repeat(MAX_REPORT_BYTES as usize)).unwrap();
        let error = append_report(
            dir.path(),
            &share(None, "preview"),
            ShareProvenance::default(),
            &[],
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "clipboard_report_full");
        assert!(!error.retryable);
        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_REPORT_BYTES);
    }

    #[test]
    fn clearing_reports_removes_the_file_and_resets_the_count() {
        let dir = tempfile::tempdir().unwrap();
        append_report(
            dir.path(),
            &share(None, "preview"),
            ShareProvenance::default(),
            &[],
            false,
        )
        .unwrap();
        let info = clear_reports(dir.path()).unwrap();
        assert_eq!(info.count, 0);
        assert!(!report_path(dir.path()).exists());
        // Clearing an already-absent file is fine.
        let info = clear_reports(dir.path()).unwrap();
        assert_eq!(info.count, 0);
    }

    #[test]
    fn ensure_creates_an_empty_file_for_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        let path = ensure_report_file(dir.path()).unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn no_report_is_written_until_append_is_called() {
        let dir = tempfile::tempdir().unwrap();
        let info = report_info(dir.path());
        assert_eq!(info.count, 0);
        assert!(!report_path(dir.path()).exists());
    }

    #[test]
    fn an_append_that_would_overshoot_the_byte_cap_is_refused_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = report_path(dir.path());
        let almost_full = (MAX_REPORT_BYTES - 8) as usize;
        fs::write(&path, "x".repeat(almost_full)).unwrap();
        let error = append_report(
            dir.path(),
            &share(None, "preview"),
            ShareProvenance::default(),
            &[],
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "clipboard_report_full");
        assert!(!error.retryable);
        assert_eq!(fs::metadata(&path).unwrap().len(), almost_full as u64);
        assert!(!fs::read_to_string(&path).unwrap().contains('\n'));
    }

    #[cfg(unix)]
    #[test]
    fn report_files_are_owner_only_on_unix() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = ensure_report_file(dir.path()).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // Tighten a pre-existing loose file before appending sensitive data.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        append_report(
            dir.path(),
            &share(None, "preview"),
            ShareProvenance::default(),
            &[],
            false,
        )
        .unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn report_spans_use_enabled_custom_rules() {
        use fluxy_sensitive::{CustomRule, MaskStyle, RuleMatchMode, SensitivityKind};

        let dir = tempfile::tempdir().unwrap();
        let raw = "tag PRJ-1234 end";
        let rule = CustomRule {
            id: "project".into(),
            name: "Project code".into(),
            pattern: "PRJ-[0-9]{4}".into(),
            mode: RuleMatchMode::Regex,
            case_sensitive: false,
            kind: SensitivityKind::Custom,
            mask: MaskStyle::KeepEnds { head: 2, tail: 2 },
            enabled: true,
            priority: 10,
        };
        append_report(
            dir.path(),
            &share(Some(raw), "tag PR••••••34 end"),
            ShareProvenance::default(),
            std::slice::from_ref(&rule),
            false,
        )
        .unwrap();

        let contents = fs::read_to_string(report_path(dir.path())).unwrap();
        let line: serde_json::Value =
            serde_json::from_str(contents.lines().next().unwrap()).unwrap();
        let start = raw.find("PRJ-1234").unwrap();
        let spans = line["spans"].as_array().unwrap();
        assert!(
            spans.iter().any(|span| {
                span["start"] == start
                    && span["end"] == start + "PRJ-1234".len()
                    && span["kind"] == "custom"
            }),
            "{spans:?}"
        );
    }
}
