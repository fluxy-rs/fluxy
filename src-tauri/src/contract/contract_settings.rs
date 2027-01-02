//! AppState network selection, settings, clipboard watcher and autostart-state mutation.

use super::*;

use crate::clipboard::ClipboardContent;

impl AppState {
    /// Validate and apply a new interface selection for this run; the choice is
    /// never persisted. A selection that cannot be parsed or that violates the
    /// loopback rule is rejected here with 2003. An interface that is merely
    /// missing is handled by the runtime's automatic fallback once it tries to
    /// bind, and 2003 is reported only when nothing usable is left.
    pub fn set_network_selection(
        &self,
        mode: &str,
        interface_id: Option<String>,
        address: Option<String>,
    ) -> Result<NetworkStatusView, IpcError> {
        let mode = match mode {
            "auto" => fluxy_net::interface::SelectionMode::Auto,
            "manual" => fluxy_net::interface::SelectionMode::Manual,
            other => {
                return Err(IpcError {
                    code: "network_unavailable".into(),
                    code_number: 2003,
                    message: format!("{other} is not a selection mode"),
                    retryable: false,
                });
            }
        };
        let interface_id = interface_id.filter(|value| !value.trim().is_empty());
        let address = address.filter(|value| !value.trim().is_empty());
        let (port, dev_loopback) = {
            let engine = self.lock_engine()?;
            (
                engine.config().listen_port,
                engine.config().dev_allow_loopback,
            )
        };
        let parsed = match address.as_deref() {
            Some(text) => {
                Some(
                    fluxy_net::interface::parse_address(text).map_err(|error| IpcError {
                        code: "network_unavailable".into(),
                        code_number: 2003,
                        message: error.to_string(),
                        retryable: true,
                    })?,
                )
            }
            None => None,
        };
        let selection = fluxy_net::NetworkSelection {
            mode,
            interface_id,
            address: parsed.map(|(address, _scope)| address),
            port,
            dev_loopback,
        };
        self.network.apply_selection(selection)?;
        // A rebind closes the current sessions. Pause moving transfers first
        // so they keep a checkpoint and can resume rather than fail.
        self.transfer.pause_active();
        self.network.restart_preserving_chat();
        Ok(self.network.status())
    }

    /// Persist which address family automatic selection prefers and apply it
    /// immediately. In auto mode the listener is restarted so the new family is
    /// picked at once; a manual choice is left alone and the next automatic
    /// fallback uses the preference.
    pub fn set_ip_preference(&self, preference: &str) -> Result<NetworkStatusView, IpcError> {
        let Some(preference) = fluxy_net::interface::IpPreference::parse(preference) else {
            return Err(IpcError {
                code: "network_unavailable".into(),
                code_number: 2003,
                message: "the IP preference must be ipv4 or ipv6".into(),
                retryable: false,
            });
        };
        let (changed, mode) = {
            let mut engine = self.lock_engine()?;
            let previous = engine.config().ip_preference;
            let config = engine.set_ip_preference(preference)?;
            (previous != preference, config.network.mode)
        };
        if changed {
            if mode == fluxy_net::interface::SelectionMode::Auto {
                // The listener is about to move to another family; pause active
                // transfers first so they resume from their checkpoints.
                self.transfer.pause_active();
                self.network.restart_preserving_chat();
            }
            self.hub.bump_snapshot();
        }
        Ok(self.network.status())
    }

    pub fn start_network(&self) {
        self.network.start();
        // The listener binds asynchronously; publish a snapshot once it has so
        // the UI shows the port the OS actually chose rather than the 0 the
        // config means "any".
        let hub = self.hub.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            hub.bump_snapshot();
        });
    }

    pub fn stop_network(&self) {
        self.network.stop();
    }

    pub(super) fn lock_engine(&self) -> Result<MutexGuard<'_, Engine>, IpcError> {
        self.engine
            .lock()
            .map_err(|_| IpcError::internal("engine state poisoned"))
    }

    /// Whether the local sensitive-content detection master switch is on.
    /// The report command checks this so a share retained from before the
    /// switch was turned off cannot still produce new report entries.
    pub fn clipboard_detection_enabled(&self) -> bool {
        self.lock_engine()
            .map(|engine| engine.config().clipboard_detect_sensitive)
            .unwrap_or(true)
    }

    /// Mark the value currently on the clipboard as sensitive or not
    /// sensitive for this session. Sends of the same text consult the mark
    /// before content rules and the platform source marker.
    pub fn mark_clipboard_current(&self, mark: ClipboardManualMark) -> Result<(), IpcError> {
        if !self.clipboard_detection_enabled() {
            return Err(crate::clipboard::mark_unavailable());
        }
        self.chat.mark_clipboard_current(mark)
    }

    /// Apply a manual override to one retained clipboard share.
    pub fn mark_clipboard_share(
        &self,
        offer_id: &str,
        mark: ClipboardManualMark,
    ) -> Result<ClipboardShareView, IpcError> {
        if !self.clipboard_detection_enabled() {
            return Err(crate::clipboard::mark_unavailable());
        }
        self.chat.mark_clipboard_share(offer_id, mark)
    }

    /// File one user-reported false positive for a retained share.
    ///
    /// The detection master switch gates this command: turning detection off
    /// must stop new report entries even for a share from before the switch
    /// changed. The gate runs before the share lookup, so a disabled switch is
    /// reported as such and never creates the report file.
    pub fn report_clipboard_false_positive(
        &self,
        offer_id: &str,
    ) -> Result<ClipboardReportInfo, IpcError> {
        if !self.clipboard_detection_enabled() {
            return Err(IpcError {
                code: "clipboard_report_disabled".into(),
                code_number: 4306,
                message: "sensitive-content detection is off; false positives are not recorded"
                    .into(),
                retryable: false,
            });
        }
        let dir = self
            .engine_data_dir()
            .ok_or_else(|| IpcError::internal("the data directory is unavailable"))?;
        let share = self
            .chat
            .clipboard_share(offer_id)
            .ok_or_else(|| IpcError {
                code: "clipboard_share_missing".into(),
                code_number: 4306,
                message: "the clipboard share is no longer available to report".into(),
                retryable: false,
            })?;
        let provenance = self.chat.clipboard_provenance(offer_id);
        let rules = self.chat.clipboard_custom_rules();
        let high_entropy = self.chat.clipboard_high_entropy_detection();
        crate::clipboard_reports::append_report(&dir, &share, provenance, &rules, high_entropy)
    }

    pub fn status(&self) -> Result<EngineStatusView, IpcError> {
        let engine = self.lock_engine()?;
        Ok(engine.status().into())
    }

    /// The settings view the UI should display. The login-item location lives
    /// outside the config, so every snapshot that reaches the frontend carries
    /// the backend's answer rather than an empty string.
    /// The data directory, for the handful of files the shell puts beside the
    /// engine's own state (the mobile markers).
    pub fn engine_data_dir(&self) -> Option<PathBuf> {
        self.lock_engine()
            .ok()
            .map(|engine| engine.paths().data_dir.clone())
    }

    /// Directory holding the rotating runtime log files.
    pub fn engine_log_dir(&self) -> Option<PathBuf> {
        self.lock_engine()
            .ok()
            .map(|engine| engine.paths().log_dir.clone())
    }

    pub(super) fn settings_view(&self, config: &AppConfig) -> SettingsSnapshot {
        let mut settings = SettingsSnapshot::from(config);
        settings.autostart_location = self.startup.location();
        settings.receive_dir = self.transfer.receive_root().display().to_string();
        #[cfg(target_os = "android")]
        {
            settings.receive_dir = self.transfer.receive_dir_label();
            settings.receive_dir_ready = self.transfer.receive_dir_ready();
        }
        settings
    }

    /// Mirror the Android folder picker's answer onto the runtime.
    #[cfg(target_os = "android")]
    pub fn set_receive_dir_state(&self, ready: bool, label: &str) {
        self.transfer.set_receive_dir_state(ready, label);
        self.hub.bump_snapshot();
    }

    /// Persist where received files land and switch the runtime to it. A path
    /// that cannot be created or is a file is refused with 3003.
    pub fn set_receive_dir(&self, directory: Option<String>) -> Result<SettingsSnapshot, IpcError> {
        // Android's destination is a SAF grant the picker already stored, not a
        // path the config could hold. Answer with the current view so the
        // caller refreshes instead of writing the label into the config.
        #[cfg(target_os = "android")]
        {
            let _ = directory;
            let engine = self.lock_engine()?;
            Ok(self.settings_view(engine.config()))
        }
        #[cfg(not(target_os = "android"))]
        {
            let directory = directory
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .map(PathBuf::from);
            let (config, receive_root) = {
                let mut engine = self.lock_engine()?;
                let config = engine.set_receive_dir(directory)?;
                // "Restore default" stores None; the old code then passed the
                // *current* transfer root back as the new root, so the default
                // did not take effect until a restart.
                let root = engine.receive_dir();
                (config, root)
            };
            self.transfer.set_receive_root(receive_root);
            self.hub.bump_snapshot();
            Ok(self.settings_view(&config))
        }
    }

    /// Persist a new active-transfer cap, start whatever the new room allows,
    /// and return the settings the UI should display.
    pub fn set_transfer_concurrency(&self, limit: u32) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_max_active_transfers(limit)?
        };
        self.transfer.pump_queue();
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist a new device name. The name is advertised over mDNS and sent in
    /// the handshake, so a real change restarts the LAN runtime the same way an
    /// identity rotation does; the UI warns about that before saving.
    pub fn device_name(&self) -> Option<String> {
        self.lock_engine()
            .ok()
            .map(|engine| engine.config().device_name.clone())
    }

    pub fn set_device_name(&self, name: String) -> Result<SettingsSnapshot, IpcError> {
        if self.network.pairing_in_progress() {
            return Err(IpcError {
                code: "pairing_busy".into(),
                code_number: 4105,
                message: "finish or cancel the current pairing before renaming".into(),
                retryable: true,
            });
        }
        let (config, changed) = {
            let mut engine = self.lock_engine()?;
            let previous = engine.config().device_name.clone();
            let config = engine.set_device_name(&name)?;
            let changed = config.device_name != previous;
            (config, changed)
        };
        // The handshake announces this name; keep it in step with the config.
        fluxy_net::set_local_device_name(config.device_name.clone());
        if changed {
            // Renaming restarts discovery and the QUIC listener, which closes
            // the sessions transfers are using. Pause first for the same reason
            // as a network rebind, so they resume from checkpoints.
            self.transfer.pause_active();
            self.network.restart_preserving_chat();
        }
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist whether incoming transfers are accepted without asking. Read
    /// when an offer arrives, so changing it mid-session takes effect at once.
    pub fn set_auto_accept(&self, enabled: bool) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_auto_accept_transfers(enabled)?
        };
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist the desktop-notification preference and apply it immediately.
    pub fn set_notifications(&self, enabled: bool) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_notifications(enabled)?
        };
        self.notifier.set_enabled(enabled);
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist the debug-logging switch and reload the filter.
    ///
    /// The config is written first: if saving fails the level stays where the
    /// user left it, rather than a restart silently reverting it.
    pub fn set_debug_logging(&self, enabled: bool) -> Result<SettingsSnapshot, IpcError> {
        let previous = self.lock_engine()?.config().debug_logging;
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_debug_logging(enabled)?
        };
        if let Err(error) = fluxy_app::logging::set_debug(enabled) {
            // The file already says `enabled` but the filter did not move. Put
            // the old value back so the panel, the file and the logger agree;
            // the caller sees the failure and the switch stays where it was.
            let mut rollback_error = None;
            if let Ok(mut engine) = self.lock_engine()
                && let Err(cause) = engine.set_debug_logging(previous)
            {
                // The file could not be restored either; memory follows the
                // filter so no snapshot reports a level it is not using.
                engine.override_debug_logging(previous);
                rollback_error = Some(cause.to_string());
            }
            self.hub.bump_snapshot();
            let message = match rollback_error {
                Some(cause) => format!("{error}; the switch could not be restored: {cause}"),
                None => error.to_string(),
            };
            return Err(IpcError::internal(message));
        }
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist the automatic clipboard-send switch. The watcher reads the
    /// preference on every tick, so flipping it takes effect immediately.
    pub fn set_auto_clipboard(&self, enabled: bool) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_auto_clipboard(enabled)?
        };
        // The tray check item mirrors the same preference, so a change from the
        // settings page keeps the menu honest.
        self.notifier.set_auto_clipboard_checked(enabled);
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist the sensitive-content detection master switch. The send path
    /// reads it per offer, so the next share uses the new value.
    pub fn set_clipboard_detect_sensitive(
        &self,
        enabled: bool,
    ) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_clipboard_detect_sensitive(enabled)?
        };
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist whether sensitive spans are redacted from the transmitted
    /// payload. Off by default; ignored while detection is off.
    pub fn set_clipboard_redact_sensitive(
        &self,
        enabled: bool,
    ) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_clipboard_redact_sensitive(enabled)?
        };
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Persist the opt-in high-entropy heuristic switch. Off by default and
    /// ignored while detection is off; the next local classification reads it.
    pub fn set_clipboard_high_entropy_detection(
        &self,
        enabled: bool,
    ) -> Result<SettingsSnapshot, IpcError> {
        let config = {
            let mut engine = self.lock_engine()?;
            engine.set_clipboard_high_entropy_detection(enabled)?
        };
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Watch the local clipboard while the automatic-send switch is on.
    ///
    /// The plan asks for a 300 ms debounced read, so the watcher only offers a
    /// value that has looked the same for a full debounce window. It never
    /// offers content that arrived from a peer and never offers the same
    /// content twice, which is what keeps two watching devices from looping.
    /// Every offer goes to each online trusted device; the receiver still
    /// applies its own per-device receive policy.
    pub fn start_clipboard_watch(&self) {
        let engine = self.engine.clone();
        let network = self.network.clone();
        let chat = self.chat.clone();
        tauri::async_runtime::spawn(async move {
            let mut watcher = ClipboardWatcher::new();
            let mut cache = ClipboardWatchCache::default();
            let mut watching = false;
            loop {
                tokio::time::sleep(CLIPBOARD_POLL_INTERVAL).await;
                if !auto_clipboard_enabled(&engine) {
                    // Off drops the pending candidate, so a later enable starts
                    // from a fresh observation instead of sending stale content.
                    if watching {
                        watcher.reset();
                        cache.reset();
                        watching = false;
                    }
                    continue;
                }
                if !watching {
                    // Enabling only syncs what is copied from now on; whatever is
                    // already on the clipboard is recorded, not sent.
                    chat.prime_clipboard_watch(&mut watcher);
                    cache.reset();
                    watching = true;
                }
                let now = Instant::now();
                // The token is the platform's word on whether the clipboard
                // changed; an unchanged one reuses the last read instead of
                // hashing a megabyte every 300 ms.
                let token = clipboard_change_token();
                let Some(candidate) =
                    chat.clipboard_watch_tick(&mut watcher, &mut cache, token, now)
                else {
                    continue;
                };
                let content = ClipboardContent {
                    text: candidate.text,
                    source_mark: candidate.source_mark,
                };
                // Each online trusted device decides for itself; offline devices
                // are skipped so the watcher cannot build a backlog.
                for peer in online_trusted_peers(&engine, &network, &chat) {
                    if let Err(error) = chat.share_clipboard_content(peer, content.clone()).await {
                        tracing::debug!(code = %error.code, "automatic clipboard share skipped");
                    }
                }
            }
        });
    }
}
