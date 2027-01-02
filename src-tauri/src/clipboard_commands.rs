//! Clipboard sensitivity settings and local false-positive report commands.

use tauri::State;

use crate::contract::{
    AppState, ClipboardCustomRule, ClipboardManualMark, ClipboardReportInfo, ClipboardShareView,
    IpcError, SettingsSnapshot,
};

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

/// Enable the opt-in low-confidence high-entropy heuristic. Off by default
/// and ignored while sensitive-content detection is off.
#[tauri::command]
#[specta::specta]
pub fn set_clipboard_high_entropy_detection(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<SettingsSnapshot, IpcError> {
    state.set_clipboard_high_entropy_detection(enabled)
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
    state.report_clipboard_false_positive(&offer_id)
}

/// Mark the value currently on the clipboard as sensitive or not sensitive for
/// this session. The next sends of that exact text follow the mark.
#[tauri::command]
#[specta::specta]
pub async fn clipboard_mark_current(
    state: State<'_, AppState>,
    mark: ClipboardManualMark,
) -> Result<(), IpcError> {
    if !state.clipboard_detection_enabled() {
        return Err(crate::clipboard::mark_unavailable());
    }
    let chat = state.chat.clone();
    crate::commands::off_thread(move || chat.mark_clipboard_current(mark)).await
}

/// Override one retained share's sensitivity for local display and reports.
#[tauri::command]
#[specta::specta]
pub fn clipboard_mark_share(
    state: State<'_, AppState>,
    offer_id: String,
    mark: ClipboardManualMark,
) -> Result<ClipboardShareView, IpcError> {
    state.mark_clipboard_share(&offer_id, mark)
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

/// The saved user-defined clipboard rules.
#[tauri::command]
#[specta::specta]
pub fn clipboard_rules_list(
    state: State<'_, AppState>,
) -> Result<Vec<ClipboardCustomRule>, IpcError> {
    state.clipboard_rules()
}

/// Validate and persist a complete list of user-defined clipboard rules.
#[tauri::command]
#[specta::specta]
pub fn clipboard_rules_save(
    state: State<'_, AppState>,
    rules: Vec<ClipboardCustomRule>,
) -> Result<Vec<ClipboardCustomRule>, IpcError> {
    state.save_clipboard_rules(rules)
}

/// Import a rule file (versioned envelope or bare array) and replace the list.
#[tauri::command]
#[specta::specta]
pub fn clipboard_rules_import(
    state: State<'_, AppState>,
    json: String,
) -> Result<Vec<ClipboardCustomRule>, IpcError> {
    state.import_clipboard_rules(&json)
}

/// Export the saved rules as a versioned JSON envelope for sharing/backup.
#[tauri::command]
#[specta::specta]
pub fn clipboard_rules_export(state: State<'_, AppState>) -> Result<String, IpcError> {
    state.export_clipboard_rules()
}

/// Copy the exported rule JSON to the local clipboard through the app's
/// clipboard state. The write claims the digest so Auto send clipboard skips
/// this app-generated copy instead of offering the rule patterns to peers.
#[tauri::command]
#[specta::specta]
pub async fn clipboard_rules_copy(state: State<'_, AppState>) -> Result<(), IpcError> {
    let json = state.export_clipboard_rules()?;
    let chat = state.chat.clone();
    crate::commands::off_thread(move || chat.copy_clipboard_text(&json)).await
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
