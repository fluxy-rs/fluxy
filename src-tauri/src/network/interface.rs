//! Interface selection and the list the settings page shows.
//!
//! Everything here is a pure decision over a table the caller already has,
//! which is what makes it testable without a socket or a runtime.

use std::net::{IpAddr, Ipv4Addr};

use fluxy_app::AppConfig;
use fluxy_net::interface::{
    AddressInfo, InterfaceInfo, IpPreference, Selection, SelectionError, SelectionMode,
    chooser_order, select_auto, select_manual,
};

use crate::contract::InterfaceOptionView;

/// What the listener binds: the plan's selection plus the facts the UI needs.
#[derive(Debug, Clone)]
pub(super) struct Binding {
    pub(super) selection: Selection,
    pub(super) mode: SelectionMode,
    pub(super) local_addresses: Vec<String>,
}

impl Binding {
    pub(super) fn loopback(&self) -> bool {
        self.selection.interface.is_loopback()
    }

    /// The interface name the UI shows. The settings page sends the platform
    /// identifier from `interface_options` back, never this string.
    pub(super) fn interface(&self) -> Option<String> {
        Some(self.selection.interface.label.clone())
    }
}

/// Pick the local address from the session preference. This is the raw binder:
/// `choose_startup_binding` wraps it so a stale manual choice is retried with
/// the automatic pick instead of surfaced as 2003, and `reconcile` does the same
/// when its address vanishes while bound, because the choice is only valid for
/// the network it was made on.
///
/// The interface table answers whenever it exists, on every platform. Android
/// used to skip it on the belief that SELinux always hides the interfaces; a
/// car head unit reports wlan0 and eth0, and with the table ignored a manual
/// pick bound the platform's default address instead - the setting applied,
/// the IP never moved.
pub(super) fn choose_binding(
    config: &AppConfig,
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    mobile: Option<&tauri_plugin_fluxy_mobile::LocalNetworkInfo>,
) -> Result<Binding, SelectionError> {
    if !interfaces.is_empty() {
        let local_addresses = interfaces
            .iter()
            .filter(|interface| !interface.is_loopback())
            .flat_map(|interface| {
                interface.addresses.iter().map(|address| {
                    format!("{} {}", interface.label, address.display(&interface.label))
                })
            })
            .collect::<Vec<_>>();
        let selection = match config.network.mode {
            SelectionMode::Manual => select_manual(
                interfaces,
                config.network.interface_id.as_deref().unwrap_or_default(),
                config.network.address.as_deref().unwrap_or_default(),
                config.dev_allow_loopback,
            )?,
            SelectionMode::Auto => select_auto(
                interfaces,
                default_route,
                config.dev_allow_loopback,
                config.ip_preference,
            )?,
        };
        return Ok(Binding {
            selection,
            mode: config.network.mode,
            local_addresses,
        });
    }

    // No table: some Android builds hide sysfs and proc under SELinux, and the
    // platform plugin is then the only source. Binding the real address
    // matters - 0.0.0.0 leaves the socket path-ambiguous, measured out as a
    // 32 s delay before an inbound QUIC stream and as lost control frames -
    // and SO_BINDTODEVICE is unavailable there, so the address is the lever.
    if let SelectionMode::Manual = config.network.mode {
        // A manual pick cannot be honoured without a table. Saying so beats
        // binding another address and reporting success.
        return Err(SelectionError::MissingInterface(
            config.network.interface_id.clone().unwrap_or_default(),
        ));
    }
    let mut candidates = mobile
        .map(|info| {
            info.addresses
                .iter()
                .filter_map(|text| text.parse::<IpAddr>().ok())
                .map(AddressInfo::new)
                .filter(|address| address.is_selectable() && !address.address.is_loopback())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    // A private address of the preferred family is the LAN path; anything else
    // is a last resort. Link-local candidates were filtered above.
    candidates.sort_by_key(|address| {
        (
            u8::from(!config.ip_preference.matches(address.address)),
            u8::from(!address.private),
            address.address,
        )
    });
    let address = candidates
        .first()
        .map(|address| address.address)
        .unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let name = mobile
        .and_then(|info| info.interface.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "any".into());
    tracing::info!(%address, %name, candidates = candidates.len(), "the listener binds the platform address");
    Ok(Binding {
        selection: Selection {
            interface: InterfaceInfo {
                label: name.clone(),
                name,
                description: None,
                index: 0,
                kind: fluxy_net::interface::InterfaceKind::Other,
                up: true,
                addresses: Vec::new(),
            },
            address,
            source: fluxy_net::interface::SelectionSource::FirstAvailable,
        },
        mode: config.network.mode,
        local_addresses: Vec::new(),
    })
}

/// The startup binding and whether a stale manual choice was dropped for it.
#[derive(Debug, Clone)]
pub(super) struct StartupBinding {
    pub(super) binding: Binding,
    pub(super) fell_back: bool,
}

/// Pick the binding at startup. A manual choice can already be stale by the time
/// the listener restarts (DHCP moved the address between the click and the
/// rebind), so drop it and try the automatic pick just as the two-second monitor
/// does; if automatic selection has no candidate either, report that error.
pub(super) fn choose_startup_binding(
    config: &AppConfig,
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    mobile: Option<&tauri_plugin_fluxy_mobile::LocalNetworkInfo>,
) -> Result<StartupBinding, SelectionError> {
    match choose_binding(config, interfaces, default_route, mobile) {
        Ok(binding) => Ok(StartupBinding {
            binding,
            fell_back: false,
        }),
        Err(_) if config.network.mode == SelectionMode::Manual => {
            let mut automatic = config.clone();
            automatic.network = fluxy_app::NetworkPreference::auto();
            choose_binding(&automatic, interfaces, default_route, mobile).map(|binding| {
                StartupBinding {
                    binding,
                    fell_back: true,
                }
            })
        }
        Err(error) => Err(error),
    }
}

/// What the two-second interface poll decided.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(super) enum Reconcile {
    /// The current address is still the right one.
    Keep,
    /// A different address is now the right one.
    Rebind(Box<Selection>),
    /// The manual address is gone; switch to the automatic pick instead of
    /// pinning the device to an address the network no longer has.
    Fallback(Box<Selection>),
    /// No usable address is left; report 2003 and keep watching for one.
    Lost(String),
}

/// Compare the live interface table with what is bound.
///
/// Automatic mode follows the network: a better candidate (or the current one
/// disappearing) moves the listener. A manual choice belongs to the network it
/// was picked on: when that address vanishes the automatic pick takes over
/// (`Fallback`), so a changed network never strands the device on an old IP.
/// Only when automatic selection has no candidate is the loss reported, so the
/// UI can show the recovery steps.
pub(super) fn reconcile(
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    mode: SelectionMode,
    current: &Selection,
    allow_loopback: bool,
    preference: IpPreference,
) -> Reconcile {
    // Old Android builds bound the wildcard and had no interface table. Newer
    // Android reads the real table (choose_binding uses it), so only keep the
    // wildcard when the table is actually empty; otherwise reconcile normally.
    #[cfg(target_os = "android")]
    if interfaces.is_empty() {
        let _ = (
            interfaces,
            default_route,
            mode,
            current,
            allow_loopback,
            preference,
        );
        return Reconcile::Keep;
    }
    {
        match mode {
            SelectionMode::Manual => {
                let present = interfaces.iter().find(|interface| {
                    interface.name.eq_ignore_ascii_case(&current.interface.name)
                        && interface.up
                        && interface.address(current.address).is_some()
                });
                match present {
                    Some(interface) if interface.index == current.interface.index => {
                        Reconcile::Keep
                    }
                    Some(interface) => Reconcile::Rebind(Box::new(Selection {
                        interface: interface.clone(),
                        address: current.address,
                        source: current.source,
                    })),
                    None => {
                        match select_auto(interfaces, default_route, allow_loopback, preference) {
                            Ok(selection) => Reconcile::Fallback(Box::new(selection)),
                            Err(error) => Reconcile::Lost(format!(
                                "the chosen address {} on {} is gone ({error})",
                                current.display_address(),
                                current.interface.label
                            )),
                        }
                    }
                }
            }
            SelectionMode::Auto => {
                match select_auto(interfaces, default_route, allow_loopback, preference) {
                    Err(error) => Reconcile::Lost(error.to_string()),
                    Ok(selection)
                        if selection.address == current.address
                            && selection.interface.name == current.interface.name
                            && selection.interface.index == current.interface.index =>
                    {
                        Reconcile::Keep
                    }
                    Ok(selection) => Reconcile::Rebind(Box::new(selection)),
                }
            }
        }
    }
}
/// The interface list the settings page shows, best candidate first. Link-local
/// addresses are left out and the preferred family leads each adapter's list.
pub(super) fn interface_options(
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    recommended: Option<&str>,
    preference: IpPreference,
) -> Vec<InterfaceOptionView> {
    chooser_order(interfaces, default_route, preference)
        .into_iter()
        .map(|interface| InterfaceOptionView {
            addresses: interface
                .selectable_addresses(preference)
                .iter()
                .map(|address| address.display(&interface.label))
                .collect(),
            recommended: recommended.is_some_and(|name| name.eq_ignore_ascii_case(&interface.name)),
            default_route: default_route
                .is_some_and(|name| name.eq_ignore_ascii_case(&interface.name)),
            virtual_adapter: interface.is_virtual(),
            up: interface.up,
            kind: interface.kind.as_str().into(),
            index: interface.index,
            label: interface.label.clone(),
            name: interface.name.clone(),
        })
        .collect()
}
