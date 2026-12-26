//! AppState construction, lifecycle, autostart reconciliation and event emitters.

use super::*;

impl AppState {
    pub fn new(engine: Engine) -> Self {
        Self::with_startup(engine, platform_backend())
    }

    /// Build the state over an explicit login-item backend so tests never touch
    /// the real Run key or autostart directory.
    pub fn with_startup(engine: Engine, startup: Arc<dyn StartupBackend>) -> Self {
        let engine = Arc::new(Mutex::new(engine));
        let hub = Arc::new(EventHub::new());
        let notifier = Arc::new(Notifier::default());
        // Apply the persisted preference before the runtime can emit anything.
        if let Ok(guard) = engine.lock() {
            notifier.set_enabled(guard.config().notifications);
        }
        let chat = ChatRuntime::with_notifier(engine.clone(), hub.clone(), notifier.clone());
        let transfer = TransferRuntime::new(engine.clone(), hub.clone());
        transfer.attach_chat(chat.clone());
        transfer.attach_notifier(notifier.clone());
        chat.attach_transfer(transfer.clone());
        let network = NetworkRuntime::new(engine.clone(), hub.clone(), chat.clone());
        // A network change pauses active transfers before the listener goes
        // down, so each one keeps its checkpoint instead of failing.
        let transfer_for_rebind = transfer.clone();
        network.attach_rebind_hook(Arc::new(move || transfer_for_rebind.pause_active()));
        Self {
            engine,
            hub,
            network,
            chat,
            transfer,
            notifier,
            startup,
            quitting: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Persist the autostart preference and write the platform login item.
    ///
    /// The login item is written first: if the platform refuses, the preference
    /// stays untouched so the UI never claims something that did not happen.
    pub fn set_autostart(&self, enabled: bool) -> Result<SettingsSnapshot, IpcError> {
        let exe = std::env::current_exe().map_err(|error| {
            IpcError::internal(format!("the executable path is unavailable: {error}"))
        })?;
        let previous_enabled = self.startup.is_enabled().unwrap_or_else(|_| {
            self.lock_engine()
                .map(|engine| engine.config().autostart)
                .unwrap_or(false)
        });
        self.startup
            .set_enabled(enabled, &exe)
            .map_err(|message| IpcError {
                code: "autostart_failed".into(),
                code_number: 4601,
                message,
                retryable: false,
            })?;
        let persisted = self
            .lock_engine()
            .and_then(|mut engine| engine.set_autostart(enabled).map_err(IpcError::from));
        let config = match persisted {
            Ok(config) => config,
            Err(error) => {
                // The login item was already written. Restore its previous
                // state so a failed config save does not make it disagree
                // with the preference the app still reports.
                if let Err(message) = self.startup.set_enabled(previous_enabled, &exe) {
                    tracing::warn!(%message, "could not roll back the login item after a failed save");
                }
                return Err(error);
            }
        };
        self.notifier.set_autostart_checked(enabled);
        self.hub.bump_snapshot();
        Ok(self.settings_view(&config))
    }

    /// Repair a login item that a cleaner removed while the preference is on.
    /// Called once at startup, after the tray exists.
    pub fn reconcile_autostart(&self) {
        let enabled = self
            .lock_engine()
            .map(|engine| engine.config().autostart)
            .unwrap_or(false);
        if !enabled {
            return;
        }
        match self.startup.is_enabled() {
            Ok(true) => {}
            Ok(false) => match std::env::current_exe() {
                Ok(exe) => match self.startup.set_enabled(true, &exe) {
                    Ok(()) => tracing::info!("re-created the missing login item"),
                    Err(message) => tracing::warn!(%message, "could not re-create the login item"),
                },
                Err(error) => tracing::warn!(%error, "the executable path is unavailable"),
            },
            Err(message) => tracing::warn!(%message, "could not read the login item"),
        }
    }

    /// Ask the frontend to show the firewall and help page. The tray owns the
    /// entry point, so the shell focuses the window first.
    pub fn request_help(&self) {
        self.hub.emit(AppEvent::Shell {
            data: ShellEvent::HelpRequested,
        });
    }

    /// Mark a deliberate quit so the window-close handler stops hiding. The
    /// tray calls this before it exits.
    pub fn begin_quit(&self) {
        self.quitting
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Closing the window keeps the app running in the tray, which is the
    /// M3-04 criterion: a closed window still receives. A deliberate quit is
    /// the only close that really ends the process.
    pub fn should_hide_on_close(&self) -> bool {
        !self.is_quitting()
    }

    pub fn emit_started(&self) {
        if let Ok(snapshot) = self.snapshot() {
            let status = snapshot.status;
            self.hub.emit(AppEvent::Engine {
                data: EngineEvent::Started {
                    version: status.version,
                    device_id: status.device_id,
                    device_name: status.device_name,
                    started_at_ms: self.hub.started_at_ms(),
                },
            });
        }
    }

    pub fn emit_stopped(&self) {
        self.hub.emit(AppEvent::Engine {
            data: EngineEvent::Stopped {
                uptime_ms: self.hub.uptime_ms(),
            },
        });
    }

    pub fn emit_heartbeat(&self) {
        self.hub.emit(AppEvent::Engine {
            data: EngineEvent::Heartbeat {
                uptime_ms: self.hub.uptime_ms(),
            },
        });
    }
}
