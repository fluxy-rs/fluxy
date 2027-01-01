//! Clipboard sensitivity settings and local false-positive report commands.

use tauri::State;

use crate::contract::{AppState, ClipboardReportInfo, IpcError, SettingsSnapshot};

/// Turn the sensitive-content detection and preview-masking master switch on
/// or off. Off restores the pre-feature behaviour for the next offer.
#[tauri::command]
#[specta::specta]
pub fn set_clipboard_detect_sensitive(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SettingsSnapshot, IpcError> {
    state.set_clipboard_detect_sensitive(enabled)
}

/// Redact sensitive spans from the transmitted payload as well. Off by
/// default; ignored while detection is off.
#[tauri::command]
#[specta::specta]
pub fn set_clipboard_redact_sensitive(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SettingsSnapshot, IpcError> {
    state.set_clipboard_redact_sensitive(enabled)
}

/// Where the local false-positive report file lives and how many entries it
/// has. Nothing is uploaded from here.
#[tauri::command]
#[specta::specta]
pub fn clipboard_reports_info(state: State<'_, AppState>) -> Result<ClipboardReportInfo, IpcError> {
    let dir = state
        .engine_data_dir()
        .ok_or_else(|| IpcError::internal("the data directory is unavailable"))?;
    Ok(crate::clipboard_reports::report_info(&dir))
}

/// Append one user-reported false positive for the named share. The user opens
/// the file, checks it contains nothing sensitive, then attaches it to an
/// issue manually; the app never uploads it.
#[tauri::command]
#[specta::specta]
pub fn clipboard_report_false_positive(
    state: State<'_, AppState>,
    offer_id: String,
) -> Result<ClipboardReportInfo, IpcError> {
    if !state.clipboard_detection_enabled() {
        return Err(IpcError {
            code: "clipboard_report_disabled".into(),
            code_number: 4306,
            message: "sensitive-content detection is off; false positives are not recorded".into(),
            retryable: false,
        });
    }
    let dir = state
        .engine_data_dir()
        .ok_or_else(|| IpcError::internal("the data directory is unavailable"))?;
    let share = state
        .chat
        .clipboard_share(&offer_id)
        .ok_or_else(|| IpcError {
            code: "clipboard_share_missing".into(),
            code_number: 4306,
            message: "the clipboard share is no longer available to report".into(),
            retryable: false,
        })?;
    crate::clipboard_reports::append_report(&dir, &share)
}

/// Remove the local false-positive report file. User-initiated from settings.
#[tauri::command]
#[specta::specta]
pub fn clipboard_reports_clear(
    state: State<'_, AppState>,
) -> Result<ClipboardReportInfo, IpcError> {
    let dir = state
        .engine_data_dir()
        .ok_or_else(|| IpcError::internal("the data directory is unavailable"))?;
    crate::clipboard_reports::clear_reports(&dir)
}

/// Open the local false-positive report file in a text editor so the user can
/// review it before attaching it to an issue. Android cannot open arbitrary
/// files; the path is still shown in settings.
#[tauri::command]
#[specta::specta]
pub async fn open_clipboard_reports(state: State<'_, AppState>) -> Result<(), IpcError> {
    #[cfg(target_os = "android")]
    {
        let _ = &state;
        Err(IpcError {
            code: "unsupported".into(),
            code_number: 3001,
            message: "opening the report file is a desktop action".into(),
            retryable: false,
        })
    }
    #[cfg(not(target_os = "android"))]
    {
        let dir = state
            .engine_data_dir()
            .ok_or_else(|| IpcError::internal("the data directory is unavailable"))?;
        crate::commands::off_thread(move || {
            let path = crate::clipboard_reports::ensure_report_file(&dir)?;
            open_text_file(&path).map_err(|error| IpcError {
                code: "open_failed".into(),
                code_number: 4003,
                message: format!("cannot open the report file: {error}"),
                retryable: true,
            })
        })
        .await
    }
}

#[cfg(target_os = "windows")]
fn open_text_file(path: &std::path::Path) -> std::io::Result<()> {
    let mut child = std::process::Command::new("notepad.exe")
        .arg(path)
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_text_file(path: &std::path::Path) -> std::io::Result<()> {
    let status = std::process::Command::new("open")
        .arg("-t")
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("open exited with {status}")))
    }
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
fn open_text_file(path: &std::path::Path) -> std::io::Result<()> {
    let status = std::process::Command::new("xdg-open").arg(path).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!(
            "xdg-open exited with {status}"
        )))
    }
}
