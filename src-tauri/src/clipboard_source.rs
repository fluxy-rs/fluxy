//! Platform clipboard source markers.
//!
//! Some platforms and clipboard managers let the copying application mark a
//! clipboard value as confidential. The marker is separate from the text and
//! can outlive the owning process; this module reads it on demand and degrades
//! to [`ClipboardSourceMark::None`] whenever the platform cannot answer.
//!
//! The probe is best effort and bounded: Linux and Windows run on a helper
//! thread with a deadline so a stuck X server or a delayed-rendering clipboard
//! owner cannot wedge the sole clipboard worker. At most one probe is in flight
//! at a time; a still-stuck probe makes later probes answer `None` immediately.
//! On Android the mark arrives through the mobile plugin with the clipboard
//! read, so [`detect_platform_mark`] returns [`ClipboardSourceMark::None`] there.

#[cfg(any(target_os = "linux", windows, test))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(any(target_os = "linux", windows, test))]
use std::sync::mpsc;
#[cfg(any(target_os = "linux", windows, test))]
use std::time::Duration;

/// A platform marker that says the clipboard content came from a sensitive
/// source (a password manager, for example).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipboardSourceMark {
    /// No platform marker was observed.
    #[default]
    None,
    /// Linux (X11): the owner answered the `x-kde-passwordManagerHint` target
    /// with `secret`.
    KdePasswordManagerHint,
    /// macOS: the pasteboard advertises `org.nspasteboard.ConcealedType` or
    /// `application/x-nspasteboard-concealed-type`.
    MacConcealedType,
    /// Windows: the clipboard carries
    /// `ExcludeClipboardContentFromMonitorProcessing`, or history/cloud upload
    /// is explicitly denied with a zero DWORD.
    WindowsExcluded,
    /// Android: `ClipDescription.EXTRA_IS_SENSITIVE` was true on the clip.
    AndroidSensitive,
}

impl ClipboardSourceMark {
    /// Whether any platform marker was observed.
    pub fn is_marked(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Short stable identifier for false-positive reports; `None` for
    /// [`ClipboardSourceMark::None`].
    pub fn report_name(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::KdePasswordManagerHint => Some("kde_password_manager_hint"),
            Self::MacConcealedType => Some("macos_concealed_type"),
            Self::WindowsExcluded => Some("windows_excluded"),
            Self::AndroidSensitive => Some("android_is_sensitive"),
        }
    }
}

/// Probe the desktop clipboard for a platform sensitive marker.
///
/// On Android the mark arrives through the mobile plugin instead, so this
/// returns [`ClipboardSourceMark::None`]. Errors degrade to `None`.
pub fn detect_platform_mark() -> ClipboardSourceMark {
    #[cfg(target_os = "linux")]
    {
        linux::detect()
    }
    #[cfg(target_os = "macos")]
    {
        macos::detect()
    }
    #[cfg(windows)]
    {
        windows::detect()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        ClipboardSourceMark::None
    }
}

/// Run one platform probe on a helper thread and wait at most `deadline`.
///
/// A platform call can block indefinitely (X11 connection setup or a Windows
/// clipboard owner delaying rendering). The helper keeps ownership of its
/// platform resources until the call returns; the clipboard worker only waits
/// up to the deadline. The busy guard is released when the helper finishes,
/// including on panic, and stays set while a timed-out helper is still stuck.
#[cfg(any(target_os = "linux", windows, test))]
fn bounded_probe(
    busy: &'static AtomicBool,
    deadline: Duration,
    probe: impl FnOnce() -> Option<bool> + Send + 'static,
) -> Option<bool> {
    if busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return None;
    }
    struct BusyGuard(&'static AtomicBool);
    impl Drop for BusyGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("fluxy-clipboard-mark".into())
        .spawn(move || {
            let guard = BusyGuard(busy);
            let marked = probe().unwrap_or(false);
            drop(guard);
            let _ = sender.send(marked);
        });
    if spawned.is_err() {
        busy.store(false, Ordering::Release);
        return None;
    }
    receiver.recv_timeout(deadline).ok()
}

/// Linux/X11: whether the property bytes for `x-kde-passwordManagerHint` carry
/// the `secret` value. The property is a C-style byte string; compare after
/// the first NUL and trailing ASCII whitespace, case-insensitively.
#[cfg(any(target_os = "linux", test))]
fn kde_hint_is_secret(raw: &[u8]) -> bool {
    let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
    raw[..end].trim_ascii_end().eq_ignore_ascii_case(b"secret")
}

/// macOS pasteboard type that asks clipboard managers to conceal the content.
#[cfg(any(target_os = "macos", test))]
const MACOS_CONCEALED_TYPE: &str = "org.nspasteboard.ConcealedType";
/// Older spelling of the macOS concealed-content pasteboard type.
#[cfg(any(target_os = "macos", test))]
const MACOS_CONCEALED_TYPE_LEGACY: &str = "application/x-nspasteboard-concealed-type";

#[cfg(any(target_os = "macos", test))]
fn macos_type_marks_sensitive(type_name: &str) -> bool {
    type_name == MACOS_CONCEALED_TYPE || type_name == MACOS_CONCEALED_TYPE_LEGACY
}

#[cfg(any(target_os = "macos", test))]
fn macos_types_mark_sensitive<'a>(types: impl IntoIterator<Item = &'a str>) -> bool {
    types.into_iter().any(macos_type_marks_sensitive)
}

/// Windows clipboard format values: missing, deliberately zero, nonzero, or
/// present but unreadable/malformed (treated like not sensitive).
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowsFormatValue {
    Missing,
    Zero,
    NonZero,
    Unreadable,
}

/// Windows: whether four little-endian DWORD bytes are zero. `None` when the
/// buffer is shorter than a DWORD, which callers treat as not sensitive.
#[cfg(any(windows, test))]
fn dword_bytes_are_zero(bytes: &[u8]) -> Option<bool> {
    let raw: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw) == 0)
}

/// Windows: combine the three clipboard markers into the final decision.
/// `ExcludeClipboardContentFromMonitorProcessing` is presence-only; history and
/// cloud-upload markers only mark content sensitive when present with a zero
/// DWORD.
#[cfg(any(windows, test))]
fn classify_windows_markers(
    excluded_present: bool,
    can_include_in_history: WindowsFormatValue,
    can_upload_to_cloud: WindowsFormatValue,
) -> ClipboardSourceMark {
    if excluded_present
        || can_include_in_history == WindowsFormatValue::Zero
        || can_upload_to_cloud == WindowsFormatValue::Zero
    {
        ClipboardSourceMark::WindowsExcluded
    } else {
        ClipboardSourceMark::None
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, CreateWindowAux, Window, WindowClass};
    use x11rb::{CURRENT_TIME, NONE};

    use super::{ClipboardSourceMark, bounded_probe, kde_hint_is_secret};

    const KDE_HINT_TARGET: &[u8] = b"x-kde-passwordManagerHint";
    const PROBE_PROPERTY: &[u8] = b"FLUXY_SENSITIVE_HINT";
    /// Short enough that an unresponsive owner cannot stall a clipboard read.
    const WAIT_TIMEOUT: Duration = Duration::from_millis(80);
    const POLL_INTERVAL: Duration = Duration::from_millis(2);
    /// Covers connection setup, atom round trips and the selection wait.
    const PROBE_DEADLINE: Duration = Duration::from_millis(200);
    /// 32-bit words to request; `secret` fits many times over.
    const MAX_PROPERTY_WORDS: u32 = 64;
    static BUSY: AtomicBool = AtomicBool::new(false);

    pub(super) fn detect() -> ClipboardSourceMark {
        if bounded_probe(&BUSY, PROBE_DEADLINE, probe).unwrap_or(false) {
            ClipboardSourceMark::KdePasswordManagerHint
        } else {
            ClipboardSourceMark::None
        }
    }

    fn probe() -> Option<bool> {
        let (connection, screen_num) = x11rb::connect(None).ok()?;
        let root = connection.setup().roots.get(screen_num)?.root;
        let window = connection.generate_id().ok()?;
        // An InputOnly requestor window is enough: this client never draws and
        // only needs a window to receive the SelectionNotify event.
        connection
            .create_window(
                0,
                window,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &CreateWindowAux::new(),
            )
            .ok()?
            .check()
            .ok()?;
        let marked = query_selection(&connection, window).unwrap_or(false);
        let _ = connection.destroy_window(window);
        let _ = connection.flush();
        Some(marked)
    }

    fn query_selection(connection: &impl Connection, window: Window) -> Option<bool> {
        // Batch the three atom lookups; replies are still returned in order.
        // Creating the standard selection/target atom on first use avoids
        // mistaking a not-yet-interned target for a refusal; the property atom
        // is private to this probe.
        let selection_cookie = connection.intern_atom(false, b"CLIPBOARD").ok()?;
        let target_cookie = connection.intern_atom(false, KDE_HINT_TARGET).ok()?;
        let property_cookie = connection.intern_atom(false, PROBE_PROPERTY).ok()?;
        let selection = selection_cookie.reply().ok()?.atom;
        let target = target_cookie.reply().ok()?.atom;
        let property = property_cookie.reply().ok()?.atom;
        if selection == NONE || target == NONE || property == NONE {
            return None;
        }
        connection
            .convert_selection(window, selection, target, property, CURRENT_TIME)
            .ok()?;
        connection.flush().ok()?;
        wait_for_notify(connection, window, property)?;
        read_hint(connection, window, property)
    }

    fn wait_for_notify(connection: &impl Connection, window: Window, property: u32) -> Option<()> {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            while let Some(event) = connection.poll_for_event().ok()? {
                if let Event::SelectionNotify(notify) = event
                    && notify.requestor == window
                {
                    return (notify.property == property).then_some(());
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    fn read_hint(connection: &impl Connection, window: Window, property: u32) -> Option<bool> {
        let reply = connection
            .get_property(
                false,
                window,
                property,
                AtomEnum::ANY,
                0,
                MAX_PROPERTY_WORDS,
            )
            .ok()?
            .reply()
            .ok()?;
        Some(kde_hint_is_secret(&reply.value))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2_app_kit::NSPasteboard;

    use super::{ClipboardSourceMark, macos_types_mark_sensitive};

    pub(super) fn detect() -> ClipboardSourceMark {
        let pasteboard = NSPasteboard::generalPasteboard();
        let Some(types) = pasteboard.types() else {
            return ClipboardSourceMark::None;
        };
        // `NSArray::iter` needs the NSEnumerator feature that the app does not
        // enable; `to_vec` comes with NSPasteboard's NSArray feature.
        let names: Vec<String> = types.to_vec().iter().map(|kind| kind.to_string()).collect();
        if macos_types_mark_sensitive(names.iter().map(String::as_str)) {
            ClipboardSourceMark::MacConcealedType
        } else {
            ClipboardSourceMark::None
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    use super::{
        ClipboardSourceMark, WindowsFormatValue, bounded_probe, classify_windows_markers,
        dword_bytes_are_zero,
    };

    const EXCLUDED_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
    const HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";
    const CLOUD_FORMAT: &str = "CanUploadToCloudClipboard";
    const OPEN_ATTEMPTS: u32 = 6;
    const OPEN_RETRY_DELAY: Duration = Duration::from_millis(8);
    /// Bounds the clipboard worker wait. A delayed-rendering owner can hold
    /// `GetClipboardData` longer; that helper stays busy (and keeps the
    /// clipboard open) until the owner answers, while the worker moves on.
    const PROBE_DEADLINE: Duration = Duration::from_millis(200);
    static BUSY: AtomicBool = AtomicBool::new(false);

    /// Closes the clipboard on every exit path.
    struct ClipboardGuard;

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            let _ = unsafe { CloseClipboard() };
        }
    }

    pub(super) fn detect() -> ClipboardSourceMark {
        match bounded_probe(&BUSY, PROBE_DEADLINE, probe) {
            Some(true) => ClipboardSourceMark::WindowsExcluded,
            _ => ClipboardSourceMark::None,
        }
    }

    fn probe() -> Option<bool> {
        let excluded_format = register_format(EXCLUDED_FORMAT)?;
        let history_format = register_format(HISTORY_FORMAT)?;
        let cloud_format = register_format(CLOUD_FORMAT)?;
        let _clipboard = open_clipboard()?;
        let excluded = format_present(excluded_format);
        if excluded {
            // Presence alone classifies the value. Do not read the history or
            // cloud DWORDs here: they can use delayed rendering, and waiting on
            // them could discard an exclusion marker already observed.
            return Some(true);
        }
        let history = value_for_present_format(history_format);
        let cloud = value_for_present_format(cloud_format);
        Some(
            classify_windows_markers(false, history, cloud) == ClipboardSourceMark::WindowsExcluded,
        )
    }

    fn register_format(name: &str) -> Option<u32> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let format = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
        (format != 0).then_some(format)
    }

    fn open_clipboard() -> Option<ClipboardGuard> {
        for attempt in 0..OPEN_ATTEMPTS {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(ClipboardGuard);
            }
            if attempt + 1 < OPEN_ATTEMPTS {
                std::thread::sleep(OPEN_RETRY_DELAY);
            }
        }
        None
    }

    fn format_present(format: u32) -> bool {
        unsafe { IsClipboardFormatAvailable(format) != 0 }
    }

    fn value_for_present_format(format: u32) -> WindowsFormatValue {
        if format_present(format) {
            read_format_value(format)
        } else {
            WindowsFormatValue::Missing
        }
    }

    /// Read a clipboard format's DWORD value while the clipboard is open.
    fn read_format_value(format: u32) -> WindowsFormatValue {
        let handle: HANDLE = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return WindowsFormatValue::Missing;
        }
        let pointer = unsafe { GlobalLock(handle) };
        if pointer.is_null() {
            return WindowsFormatValue::Unreadable;
        }
        let size = unsafe { GlobalSize(handle) };
        let value = if size >= 4 {
            let mut bytes = [0u8; 4];
            unsafe { std::ptr::copy_nonoverlapping(pointer.cast::<u8>(), bytes.as_mut_ptr(), 4) };
            dword_bytes_are_zero(&bytes)
        } else {
            None
        };
        let _ = unsafe { GlobalUnlock(handle) };
        match value {
            Some(true) => WindowsFormatValue::Zero,
            Some(false) => WindowsFormatValue::NonZero,
            None => WindowsFormatValue::Unreadable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_report_names_are_stable() {
        assert_eq!(ClipboardSourceMark::None.report_name(), None);
        assert_eq!(
            ClipboardSourceMark::KdePasswordManagerHint.report_name(),
            Some("kde_password_manager_hint")
        );
        assert_eq!(
            ClipboardSourceMark::MacConcealedType.report_name(),
            Some("macos_concealed_type")
        );
        assert_eq!(
            ClipboardSourceMark::WindowsExcluded.report_name(),
            Some("windows_excluded")
        );
        assert_eq!(
            ClipboardSourceMark::AndroidSensitive.report_name(),
            Some("android_is_sensitive")
        );
    }

    #[test]
    fn only_none_is_unmarked() {
        assert_eq!(ClipboardSourceMark::default(), ClipboardSourceMark::None);
        assert!(!ClipboardSourceMark::None.is_marked());
        for mark in [
            ClipboardSourceMark::KdePasswordManagerHint,
            ClipboardSourceMark::MacConcealedType,
            ClipboardSourceMark::WindowsExcluded,
            ClipboardSourceMark::AndroidSensitive,
        ] {
            assert!(mark.is_marked());
            assert!(mark.report_name().is_some());
        }
    }

    #[test]
    fn kde_hint_accepts_only_secret() {
        assert!(kde_hint_is_secret(b"secret"));
        assert!(kde_hint_is_secret(b"secret\0"));
        assert!(kde_hint_is_secret(b"secret\r\n"));
        assert!(kde_hint_is_secret(b"Secret \0"));
        assert!(kde_hint_is_secret(b"secret\0ignored"));
        assert!(!kde_hint_is_secret(b""));
        assert!(!kde_hint_is_secret(b"\0secret"));
        assert!(!kde_hint_is_secret(b"secret-ish"));
        assert!(!kde_hint_is_secret(b"password"));
    }

    #[test]
    fn macos_types_match_both_concealed_names() {
        assert!(macos_type_marks_sensitive("org.nspasteboard.ConcealedType"));
        assert!(macos_type_marks_sensitive(
            "application/x-nspasteboard-concealed-type"
        ));
        assert!(!macos_type_marks_sensitive("public.utf8-plain-text"));
        assert!(!macos_type_marks_sensitive(
            "org.nspasteboard.TransientType"
        ));
        assert!(!macos_type_marks_sensitive(""));
    }

    #[test]
    fn macos_type_list_needs_a_concealed_entry() {
        assert!(!macos_types_mark_sensitive(["public.utf8-plain-text"]));
        assert!(macos_types_mark_sensitive([
            "public.utf8-plain-text",
            "org.nspasteboard.ConcealedType"
        ]));
        assert!(macos_types_mark_sensitive([
            "application/x-nspasteboard-concealed-type",
            "public.utf8-plain-text"
        ]));
        let empty: [&str; 0] = [];
        assert!(!macos_types_mark_sensitive(empty));
    }

    #[test]
    fn windows_dword_zero_is_sensitive() {
        assert_eq!(dword_bytes_are_zero(&[0, 0, 0, 0]), Some(true));
        assert_eq!(dword_bytes_are_zero(&[1, 0, 0, 0]), Some(false));
        assert_eq!(dword_bytes_are_zero(&[0, 0, 0, 1]), Some(false));
        assert_eq!(dword_bytes_are_zero(&[0, 0, 0, 0, 9]), Some(true));
        assert_eq!(dword_bytes_are_zero(&[0, 0, 0]), None);
        assert_eq!(dword_bytes_are_zero(&[]), None);
    }

    #[test]
    fn windows_exclusion_wins_on_presence_alone() {
        let nonzero = WindowsFormatValue::NonZero;
        assert_eq!(
            classify_windows_markers(true, nonzero, nonzero),
            ClipboardSourceMark::WindowsExcluded
        );
        assert_eq!(
            classify_windows_markers(false, WindowsFormatValue::Zero, nonzero),
            ClipboardSourceMark::WindowsExcluded
        );
        assert_eq!(
            classify_windows_markers(false, nonzero, WindowsFormatValue::Zero),
            ClipboardSourceMark::WindowsExcluded
        );
    }

    #[test]
    fn windows_missing_or_nonzero_formats_are_not_sensitive() {
        let values = [
            WindowsFormatValue::Missing,
            WindowsFormatValue::NonZero,
            WindowsFormatValue::Unreadable,
        ];
        for a in values {
            for b in values {
                assert_eq!(
                    classify_windows_markers(false, a, b),
                    ClipboardSourceMark::None
                );
            }
        }
    }

    static STUCK_BUSY: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_stuck_probe_times_out_and_blocks_further_probes_until_it_finishes() {
        let (release, wait) = mpsc::channel::<()>();
        let first = bounded_probe(&STUCK_BUSY, Duration::from_millis(15), move || {
            let _ = wait.recv();
            Some(true)
        });
        assert_eq!(
            first, None,
            "a probe blocked past the deadline must report nothing"
        );
        assert_eq!(
            bounded_probe(&STUCK_BUSY, Duration::from_millis(15), || Some(true)),
            None,
            "at most one probe may be in flight"
        );
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while STUCK_BUSY.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!STUCK_BUSY.load(Ordering::Acquire));
        assert_eq!(
            bounded_probe(&STUCK_BUSY, Duration::from_secs(1), || Some(true)),
            Some(true),
            "the next probe runs once the stuck helper finishes"
        );
    }
}
