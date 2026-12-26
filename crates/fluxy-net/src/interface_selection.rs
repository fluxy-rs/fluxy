//! Interface ordering, manual/auto selection and socket binding helpers.

use super::*;

/// Interfaces that could carry LAN traffic, best candidate first. The picker
/// walks it from the front; down adapters are not candidates.
pub fn display_order(
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    preference: IpPreference,
) -> Vec<InterfaceInfo> {
    chooser_order(interfaces, default_route, preference)
        .into_iter()
        .filter(|interface| interface.up)
        .collect()
}

/// The interface chooser lists down adapters too, after the usable ones, so
/// the UI can show them as not connected instead of silently hiding them.
/// They can never be chosen there or become an automatic candidate.
pub fn chooser_order(
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    preference: IpPreference,
) -> Vec<InterfaceInfo> {
    let mut ordered = interfaces
        .iter()
        .filter(|interface| interface.addresses.iter().any(AddressInfo::is_selectable))
        .cloned()
        .collect::<Vec<_>>();
    ordered.sort_by_key(|interface| {
        (
            u8::from(!interface.up),
            candidate_rank(interface, default_route, preference),
        )
    });
    ordered
}

/// Names and descriptions that identify a virtual adapter. Matching is a
/// prefix on the interface name and a substring on the platform description, so
/// "vEthernet (Default Switch)" and "Hyper-V Virtual Ethernet Adapter" both
/// match while a real adapter named "Ethernet" does not.
pub(super) const VIRTUAL_HINTS: &[&str] = &[
    "vethernet",
    "hyper-v",
    "vmware",
    "vmnet",
    "virtualbox",
    "vbox",
    "docker",
    "br-",
    "virbr",
    "veth",
    "wsl",
    "tailscale",
    "zerotier",
    "nordlynx",
    "wireguard",
    "openvpn",
    "softether",
    "anyconnect",
    "globalprotect",
    "fortinet",
    "sangfor",
    "easyconnect",
    "clash",
    "v2ray",
    "sing-box",
    "wintun",
    "tap",
    "tun",
    "utun",
    "wg",
    "ppp",
    "hamachi",
    "radmin",
    "npcap",
    "bluetooth",
];

/// The smallest key wins: a real adapter before a virtual one, then a
/// LAN-capable kind, then the default route, the preferred address family, a
/// private address, and finally the platform index for a stable order.
fn candidate_rank(
    interface: &InterfaceInfo,
    default_route: Option<&str>,
    preference: IpPreference,
) -> (u8, u8, u8, u8, u8, u32, String) {
    let is_default = default_route.is_some_and(|name| name.eq_ignore_ascii_case(&interface.name));
    let preferred = interface.preferred_address(preference);
    let kind_rank = match interface.kind {
        InterfaceKind::Ethernet | InterfaceKind::Wireless => 0,
        InterfaceKind::Other => 1,
        InterfaceKind::PointToPoint => 2,
        InterfaceKind::Tunnel => 3,
        InterfaceKind::Loopback => 4,
    };
    let family_rank =
        u8::from(preferred.is_some_and(|address| !preference.matches(address.address)));
    let address_rank = match preferred {
        Some(address) if address.private || address.address.is_loopback() => 0,
        Some(_) => 1,
        None => 2,
    };
    (
        u8::from(interface.is_virtual()),
        kind_rank,
        u8::from(!is_default),
        family_rank,
        address_rank,
        interface.index,
        interface.name.clone(),
    )
}

/// The automatic pick from the plan: a real adapter before a virtual one, a
/// LAN-capable kind (Ethernet/Wi-Fi) before the other kinds, the default route
/// before a non-default one, the family preferred by `preference` before the
/// other one, then a private address, Ethernet and Wi-Fi ranked equally, and a
/// tunnel only when nothing else is usable. Link-local addresses are not
/// candidates.
pub fn select_auto(
    interfaces: &[InterfaceInfo],
    default_route: Option<&str>,
    allow_loopback: bool,
    preference: IpPreference,
) -> Result<Selection, SelectionError> {
    let ordered = display_order(interfaces, default_route, preference);
    let lan = ordered
        .iter()
        .find(|interface| {
            !interface.is_loopback() && !interface.is_point_to_point() && !interface.is_tunnel()
        })
        .or_else(|| {
            // A machine whose only usable path is a VPN tunnel still gets a
            // listener; the UI reports the choice.
            ordered.iter().find(|interface| !interface.is_loopback())
        });

    if let Some(interface) = lan
        && let Some(address) = interface.preferred_address(preference)
    {
        let is_default =
            default_route.is_some_and(|name| name.eq_ignore_ascii_case(&interface.name));
        let source = if is_default {
            SelectionSource::DefaultRoute
        } else if address.private {
            SelectionSource::PrivateAddress
        } else {
            SelectionSource::FirstAvailable
        };
        return Ok(Selection {
            interface: interface.clone(),
            address: address.address,
            source,
        });
    }

    // Loopback is never part of the automatic choice; the development switch
    // only makes it a last resort so a machine with no LAN interface can still
    // run two instances.
    if allow_loopback
        && let Some(interface) = ordered.iter().find(|interface| interface.is_loopback())
        && let Some(address) = interface.preferred_address(preference)
    {
        return Ok(Selection {
            interface: interface.clone(),
            address: address.address,
            source: SelectionSource::Loopback,
        });
    }

    Err(SelectionError::Unavailable(
        "connect Ethernet or Wi-Fi, or pick an interface manually".into(),
    ))
}

/// The user's pick, validated against the interfaces that exist right now. A
/// missing interface or address is an error rather than a silent fallback.
pub fn select_manual(
    interfaces: &[InterfaceInfo],
    interface_id: &str,
    address: &str,
    allow_loopback: bool,
) -> Result<Selection, SelectionError> {
    let (wanted, _scope) = parse_address(address)?;
    let interface = interfaces
        .iter()
        .find(|interface| interface.matches(interface_id))
        .ok_or_else(|| SelectionError::MissingInterface(interface_id.to_string()))?;
    if wanted.is_loopback() && !allow_loopback {
        return Err(SelectionError::LoopbackNotAllowed);
    }
    let address = interface
        .address(wanted)
        .ok_or_else(|| SelectionError::MissingAddress {
            address: address.to_string(),
            interface: interface.name.clone(),
        })?;
    if address.link_local {
        return Err(SelectionError::LinkLocalNotAllowed);
    }
    Ok(Selection {
        interface: interface.clone(),
        address: address.address,
        source: SelectionSource::Manual,
    })
}

/// Parse an address that may carry a link-local scope: "fe80::1%Wi-Fi".
pub fn parse_address(text: &str) -> Result<(IpAddr, Option<String>), SelectionError> {
    let trimmed = text.trim();
    let (address, scope) = match trimmed.split_once('%') {
        Some((address, scope)) => (address, Some(scope.to_string())),
        None => (trimmed, None),
    };
    let address = address
        .parse::<IpAddr>()
        .map_err(|_| SelectionError::Unavailable(format!("{trimmed} is not a local address")))?;
    if address.is_unspecified() {
        return Err(SelectionError::Unavailable(format!(
            "{trimmed} is not a concrete address"
        )));
    }
    Ok((address, scope))
}

/// Format an address the way the UI shows it, adding the interface name for a
/// link-local IPv6 address.
pub fn format_address(address: IpAddr, interface: Option<&str>) -> String {
    match (address, interface) {
        (IpAddr::V6(address), Some(interface)) if is_link_local_v6(address) => {
            format!("{address}%{interface}")
        }
        _ => address.to_string(),
    }
}

/// Pin a UDP socket to one interface.
///
/// Returns `Ok(false)` when the platform has no supported option, so the caller
/// can tell the user that routing may still send traffic elsewhere instead of
/// pretending the pin happened.
pub fn bind_socket_to_interface(
    socket: &socket2::Socket,
    binding: &InterfaceBinding,
) -> std::io::Result<bool> {
    platform::bind(socket, binding)
}
