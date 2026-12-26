//! Network selection, interface monitoring, rebinding and state publication.

use super::*;

impl NetworkRuntime {
    /// Watch the interface table every two seconds.
    ///
    /// Automatic mode follows the network. A manual choice belongs to the
    /// network it was made on: when its address disappears the monitor switches
    /// to the automatic pick instead of holding a dead IP, and only reports 2003
    /// when automatic selection has no candidate left.
    pub(super) fn spawn_monitor(
        self: &Arc<Self>,
        binding: Binding,
        allow_loopback: bool,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let runtime = self.clone();
        let mut current = binding.selection;
        let mode = binding.mode;
        tauri::async_runtime::spawn(async move {
            let mut ticker = tokio::time::interval(INTERFACE_POLL_INTERVAL);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;
            let mut lost = false;
            loop {
                tokio::select! {
                    _ = shutdown.changed() => return,
                    _ = ticker.tick() => {}
                }
                let interfaces = match enumerate() {
                    Ok(interfaces) => interfaces,
                    Err(error) => {
                        tracing::warn!(%error, "interface enumeration failed");
                        continue;
                    }
                };
                let default_route = default_route_interface();
                // Read the preference every tick so changing it while a manual
                // choice is bound still reaches the next automatic fallback.
                let preference = runtime
                    .engine
                    .lock()
                    .map(|engine| engine.config().ip_preference)
                    .unwrap_or_default();
                let options = interface_options(
                    &interfaces,
                    default_route.as_deref(),
                    Some(&current.interface.name),
                    preference,
                );
                runtime.update_interface_options(options);
                match reconcile(
                    &interfaces,
                    default_route.as_deref(),
                    mode,
                    &current,
                    allow_loopback,
                    preference,
                ) {
                    Reconcile::Keep => {
                        if lost {
                            tracing::info!("the chosen address is back");
                            // mark_lost left the state at "unavailable"; without
                            // a rebind no snapshot ever restores it, so a manual
                            // choice that came back stayed stuck on the warning.
                            runtime.rebind(&current, "the chosen address is back");
                            return;
                        }
                    }
                    Reconcile::Rebind(selection) => {
                        current = *selection;
                        runtime.rebind(&current, "the network changed");
                        return;
                    }
                    Reconcile::Fallback(selection) => {
                        runtime.fallback_to_auto(&current, &selection);
                        return;
                    }
                    Reconcile::Lost(detail) => {
                        if !lost {
                            lost = true;
                            tracing::warn!(%detail, "the bound address is gone");
                        }
                        runtime.mark_lost(&current, &detail, mode);
                    }
                }
            }
        });
    }

    /// Rebind the listener after a network change. Active transfers pause first so
    /// they keep their checkpoints and resume through the normal flow.
    pub(super) fn rebind(self: &Arc<Self>, selection: &Selection, reason: &str) {
        tracing::info!(
            address = %selection.display_address(),
            interface = %selection.interface.name,
            label = %selection.interface.label,
            reason,
            "rebinding the LAN listener");
        self.run_rebind_hook();
        if let Ok(mut state) = self.state.lock() {
            state.rebind_count = state.rebind_count.saturating_add(1);
            state.last_rebind_ms = Some(now_ms());
        }
        self.restart_preserving_chat();
    }

    /// The manual address vanished with its network. Drop the session choice and
    /// keep the listener on the automatic pick: the preference is never
    /// persisted, and holding the stale address would only leave the device
    /// unreachable until someone noticed.
    ///
    /// The clear is a compare-and-set against the choice that was evaluated as
    /// stale. A monitor tick already in flight must not wipe a newer manual
    /// selection applied while it was running; that selection's own restart
    /// owns the listener instead.
    pub(super) fn fallback_to_auto(self: &Arc<Self>, stale: &Selection, next: &Selection) {
        let Ok(mut engine) = self.engine.lock() else {
            tracing::warn!("engine state poisoned; skipping the automatic fallback");
            return;
        };
        let still_stale = engine
            .network_selection()
            .ok()
            .is_some_and(|current| is_still_manual_choice(&current, stale));
        if !still_stale {
            tracing::info!(
                "a newer network choice replaced the stale manual selection; leaving that restart in charge"
            );
            return;
        }
        tracing::warn!(
            address = %stale.display_address(),
            interface = %stale.interface.name,
            "the chosen address is gone; falling back to automatic selection"
        );
        if let Err(error) = engine.set_network_selection(NetworkPreference::auto()) {
            tracing::warn!(%error, "could not clear the manual selection");
        }
        drop(engine);
        self.rebind(
            next,
            "the chosen address is gone; falling back to automatic selection",
        );
    }

    /// Report a vanished address without changing the selection (2003).
    pub(super) fn mark_lost(&self, selection: &Selection, detail: &str, mode: SelectionMode) {
        let options = self
            .state
            .lock()
            .map(|state| state.interface_options.clone())
            .unwrap_or_default();
        if let Ok(mut state) = self.state.lock() {
            state.state = "unavailable".into();
            state.detail = format!(
                "{detail}; pick another interface under Devices → Local network, or plug the network back in"
            );
            state.local_address = Some(selection.display_address());
            state.interface = Some(selection.interface.label.clone());
            state.interface_index = Some(selection.interface.index);
            state.selection_source = selection.source.as_str().into();
            // True only when a signed-in manual choice (never the automatic
            // pick) is what vanished, matching the field's documented meaning.
            state.address_lost = mode == SelectionMode::Manual;
            state.interface_options = options;
        }
        self.hub.bump_snapshot();
    }

    pub(super) fn update_interface_options(&self, options: Vec<InterfaceOptionView>) {
        // The monitor ticks every two seconds. Bumping the snapshot version on
        // an unchanged list made every later peer or trust event look stale to
        // the page, which then refetched the whole snapshot for nothing.
        let changed = match self.state.lock() {
            Ok(mut state) => {
                if state.interface_options == options {
                    false
                } else {
                    state.interface_options = options;
                    true
                }
            }
            Err(_) => false,
        };
        if changed {
            self.hub.bump_snapshot();
        }
    }

    /// Change the session selection from the device page: update the in-memory
    /// preference (it is never persisted), then restart the LAN runtime so the
    /// new address is bound immediately.
    pub fn apply_selection(&self, selection: fluxy_net::NetworkSelection) -> Result<(), IpcError> {
        {
            let mut engine = self
                .engine
                .lock()
                .map_err(|_| IpcError::internal("engine state poisoned"))?;
            let preference = fluxy_app::NetworkPreference {
                mode: selection.mode,
                interface_id: selection.interface_id.clone(),
                address: selection.address.map(|address| {
                    fluxy_net::interface::format_address(address, selection.interface_id.as_deref())
                }),
            };
            engine
                .set_network_selection(preference)
                .map_err(|error| IpcError {
                    code: "network_unavailable".into(),
                    code_number: error.code_number,
                    message: error.to_string(),
                    retryable: true,
                })?;
        }
        // Publish the mode the user just chose before the runtime moves.
        // The restart is asynchronous, so a snapshot taken here would still
        // describe the previous binding - and the settings panel seeds itself
        // from that snapshot, which is how an applied manual selection flipped
        // back to automatic for a second.
        if let Ok(mut state) = self.state.lock() {
            state.selection_mode = selection.mode.as_str().into();
            state.address_lost = false;
        }
        self.hub.bump_snapshot();
        Ok(())
    }

    pub(super) fn startup_identity(
        &self,
    ) -> Result<(AppConfig, fluxy_core::Identity, TlsIdentity), String> {
        let engine = self
            .engine
            .lock()
            .map_err(|_| "engine state poisoned".to_string())?;
        Ok((
            engine.config().clone(),
            engine.identity().clone(),
            engine.tls().clone(),
        ))
    }

    pub(super) fn network_identity(
        &self,
    ) -> Result<(fluxy_core::Identity, TlsIdentity, TrustStore, Uuid), (String, String)> {
        let engine = self
            .engine
            .lock()
            .map_err(|_| ("internal".into(), "engine state poisoned".into()))?;
        Ok((
            engine.identity().clone(),
            engine.tls().clone(),
            engine.trust_snapshot(),
            engine.identity().device_id(),
        ))
    }

    pub(super) fn set_state(&self, state: NetworkState) {
        let state_for_event = state.clone();
        if let Ok(mut current) = self.state.lock() {
            *current = state;
        }
        self.hub.bump_snapshot();
        self.hub.emit(AppEvent::Engine {
            data: EngineEvent::NetworkChanged {
                state: state_for_event.state,
                detail: state_for_event.detail,
            },
        });
    }
}
