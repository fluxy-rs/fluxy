use super::interface::{choose_binding, choose_startup_binding};
use super::*;
use fluxy_net::interface::{InterfaceInfo, IpPreference};

fn interface(
    name: &str,
    index: u32,
    kind: fluxy_net::interface::InterfaceKind,
    addresses: &[&str],
) -> InterfaceInfo {
    InterfaceInfo {
        name: name.to_string(),
        label: name.to_string(),
        description: None,
        index,
        kind,
        up: true,
        addresses: addresses
            .iter()
            .map(|text| fluxy_net::interface::AddressInfo::new(text.parse().expect("address")))
            .collect(),
    }
}

fn wifi() -> InterfaceInfo {
    interface(
        "Wi-Fi",
        12,
        fluxy_net::interface::InterfaceKind::Wireless,
        &["192.168.1.20"],
    )
}

fn ethernet() -> InterfaceInfo {
    interface(
        "Ethernet",
        7,
        fluxy_net::interface::InterfaceKind::Ethernet,
        &["10.0.0.5"],
    )
}

fn peer(port: u16, last_seen_ms: i64) -> NearbyPeer {
    NearbyPeer {
        device_id: Uuid::nil(),
        name: "Laptop".into(),
        platform: "windows".into(),
        manufacturer: "Microsoft".into(),
        model: "Surface".into(),
        os_version: "11".into(),
        addresses: vec!["192.168.1.20".parse().expect("address")],
        port,
        cert_fingerprint: [0; 32],
        last_seen_ms,
        interface: Some("Wi-Fi".into()),
        source: DiscoverySource::Gateway,
    }
}

#[test]
fn a_repeated_announcement_is_not_a_change() {
    let first = peer(5000, 1);
    // last_seen moves on every probe and must not count as news: it would
    // make the page refetch a full snapshot every probe interval.
    assert!(first.same_appearance(&peer(5000, 99)));
    assert!(!first.same_appearance(&peer(5001, 1)));
    let mut renamed = peer(5000, 1);
    renamed.name = "Other".into();
    assert!(!first.same_appearance(&renamed));
}

fn selection(interface: InterfaceInfo, address: &str) -> Selection {
    Selection {
        interface,
        address: address.parse().expect("address"),
        source: fluxy_net::interface::SelectionSource::DefaultRoute,
    }
}

/// A manual pick on a machine with more than one NIC binds that NIC. The
/// platform facts are ignored, which is what failed on the car head unit:
/// the Android branch used the plugin address and the chosen one never
/// reached the listener.
#[test]
fn a_manual_pick_beats_the_platform_address() {
    let config = AppConfig {
        network: fluxy_app::NetworkPreference {
            mode: SelectionMode::Manual,
            interface_id: Some("Ethernet".into()),
            address: Some("10.0.0.5".into()),
        },
        ..AppConfig::default()
    };
    let platform = tauri_plugin_fluxy_mobile::LocalNetworkInfo {
        gateway: None,
        interface: Some("wlan0".into()),
        addresses: vec!["192.168.43.4".into()],
        wifi: true,
        hotspot: false,
    };

    let binding = choose_binding(&config, &[wifi(), ethernet()], None, Some(&platform))
        .expect("the table answers");

    assert_eq!(binding.selection.address.to_string(), "10.0.0.5");
    assert_eq!(binding.selection.interface.name, "Ethernet");
    assert_eq!(binding.mode, SelectionMode::Manual);
}

/// Without a table the platform address is all there is, so a manual pick
/// is an error rather than a silent bind of something else.
#[test]
fn a_manual_pick_without_a_table_is_refused() {
    let config = AppConfig {
        network: fluxy_app::NetworkPreference {
            mode: SelectionMode::Manual,
            interface_id: Some("eth0".into()),
            address: Some("192.168.195.2".into()),
        },
        ..AppConfig::default()
    };
    let platform = tauri_plugin_fluxy_mobile::LocalNetworkInfo {
        gateway: None,
        interface: Some("wlan0".into()),
        addresses: vec!["192.168.43.4".into()],
        wifi: true,
        hotspot: false,
    };

    let result = choose_binding(&config, &[], None, Some(&platform));
    assert!(
        result.is_err(),
        "a manual pick must not bind another address"
    );
}

/// With no table and automatic mode, the platform link is the answer.
#[test]
fn automatic_mode_falls_back_to_the_platform_address() {
    let config = AppConfig::default();
    let platform = tauri_plugin_fluxy_mobile::LocalNetworkInfo {
        gateway: None,
        interface: Some("wlan0".into()),
        addresses: vec!["192.168.43.4".into()],
        wifi: true,
        hotspot: false,
    };

    let binding = choose_binding(&config, &[], None, Some(&platform)).expect("platform");
    assert_eq!(binding.selection.address.to_string(), "192.168.43.4");
    assert_eq!(binding.selection.interface.name, "wlan0");
}
#[test]
fn automatic_mode_follows_a_better_interface() {
    let current = selection(wifi(), "192.168.1.20");
    // The same table keeps the same address.
    assert_eq!(
        reconcile(
            &[wifi(), ethernet()],
            Some("Wi-Fi"),
            SelectionMode::Auto,
            &current,
            false,
            IpPreference::Ipv4
        ),
        Reconcile::Keep
    );
    // The default route moved to Ethernet: the listener follows it.
    match reconcile(
        &[wifi(), ethernet()],
        Some("Ethernet"),
        SelectionMode::Auto,
        &current,
        false,
        IpPreference::Ipv4,
    ) {
        Reconcile::Rebind(next) => {
            assert_eq!(next.interface.name, "Ethernet");
            assert_eq!(next.address.to_string(), "10.0.0.5");
        }
        other => panic!("expected a rebind, got {other:?}"),
    }
}

#[test]
fn ipv6_preference_changes_the_auto_pick_and_the_chooser_order() {
    let wifi = interface(
        "Wi-Fi",
        12,
        fluxy_net::interface::InterfaceKind::Wireless,
        &["192.168.1.20", "2001:db8::20", "fe80::20"],
    );
    let interfaces = vec![ethernet(), wifi];
    let v4 = choose_binding(&AppConfig::default(), &interfaces, Some("Wi-Fi"), None)
        .expect("IPv4 first");
    assert_eq!(v4.selection.interface.name, "Wi-Fi");
    assert_eq!(v4.selection.address.to_string(), "192.168.1.20");

    let config = AppConfig {
        ip_preference: IpPreference::Ipv6,
        ..AppConfig::default()
    };
    let v6 = choose_binding(&config, &interfaces, Some("Wi-Fi"), None).expect("IPv6 first");
    assert_eq!(v6.selection.interface.name, "Wi-Fi");
    assert_eq!(v6.selection.address.to_string(), "2001:db8::20");

    let options = interface_options(
        &interfaces,
        Some("Wi-Fi"),
        Some(&v6.selection.interface.name),
        IpPreference::Ipv6,
    );
    assert_eq!(options[0].name, "Wi-Fi");
    assert!(options[0].recommended);
    assert_eq!(options[0].addresses[0], "2001:db8::20");
    assert!(
        !options[0]
            .addresses
            .iter()
            .any(|address| address.contains("fe80"))
    );

    // The default-route adapter still wins: IPv6 first does not move to a
    // non-default adapter that alone has an IPv6 address.
    let still_default = choose_binding(&config, &interfaces, Some("Ethernet"), None)
        .expect("default route still wins");
    assert_eq!(still_default.selection.interface.name, "Ethernet");
    assert_eq!(still_default.selection.address.to_string(), "10.0.0.5");
}

#[test]
fn a_link_local_only_interface_is_not_a_candidate() {
    let only_link_local = interface(
        "Wi-Fi",
        12,
        fluxy_net::interface::InterfaceKind::Wireless,
        &["fe80::20", "169.254.12.3"],
    );
    assert!(choose_binding(&AppConfig::default(), &[only_link_local], None, None).is_err());
}

#[test]
fn automatic_mode_reports_a_missing_network() {
    let current = selection(wifi(), "192.168.1.20");
    match reconcile(
        &[],
        None,
        SelectionMode::Auto,
        &current,
        false,
        IpPreference::Ipv4,
    ) {
        Reconcile::Lost(detail) => assert!(detail.contains("connect Ethernet or Wi-Fi")),
        other => panic!("expected a loss, got {other:?}"),
    }
}

#[test]
fn a_replaced_manual_choice_is_not_the_stale_one() {
    let wifi_choice =
        fluxy_net::NetworkSelection::manual("Wi-Fi", "192.168.1.20".parse().unwrap(), 53000);
    assert!(is_still_manual_choice(
        &wifi_choice,
        &selection(wifi(), "192.168.1.20")
    ));
    // The same interface with a new DHCP address is a different choice.
    assert!(!is_still_manual_choice(
        &wifi_choice,
        &selection(wifi(), "192.168.1.99")
    ));
    // A newer manual selection elsewhere must win over a stale tick.
    let ethernet_choice =
        fluxy_net::NetworkSelection::manual("Ethernet", "10.0.0.5".parse().unwrap(), 53000);
    assert!(is_still_manual_choice(
        &ethernet_choice,
        &selection(ethernet(), "10.0.0.5")
    ));
    assert!(!is_still_manual_choice(
        &ethernet_choice,
        &selection(wifi(), "192.168.1.20")
    ));
    // Automatic selection is never the stale manual choice.
    let automatic = fluxy_net::NetworkSelection::auto(53000, false);
    assert!(!is_still_manual_choice(
        &automatic,
        &selection(wifi(), "192.168.1.20")
    ));
}

#[test]
fn manual_mode_falls_back_to_automatic_when_the_address_is_gone() {
    let current = selection(wifi(), "192.168.1.20");
    // Still there: keep.
    assert_eq!(
        reconcile(
            &[wifi(), ethernet()],
            Some("Ethernet"),
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4
        ),
        Reconcile::Keep
    );
    // A better interface appearing does not move a manual choice.
    assert_eq!(
        reconcile(
            &[wifi(), ethernet()],
            Some("Ethernet"),
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4
        ),
        Reconcile::Keep
    );
    // Gone: the automatic pick takes over instead of holding a dead IP.
    match reconcile(
        &[ethernet()],
        None,
        SelectionMode::Manual,
        &current,
        false,
        IpPreference::Ipv4,
    ) {
        Reconcile::Fallback(next) => {
            assert_eq!(next.interface.name, "Ethernet");
            assert_eq!(next.address.to_string(), "10.0.0.5");
        }
        other => panic!("expected a fallback, got {other:?}"),
    }
    // A disabled adapter keeps the name but loses the address; the healthy
    // interface still takes over.
    let mut down = wifi();
    down.up = false;
    assert!(matches!(
        reconcile(
            &[down, ethernet()],
            None,
            SelectionMode::Manual,
            &current,
            false,
            IpPreference::Ipv4
        ),
        Reconcile::Fallback(_)
    ));
    // The interface may stay while DHCP hands it a different address.
    let moved = interface(
        "Wi-Fi",
        12,
        fluxy_net::interface::InterfaceKind::Wireless,
        &["192.168.1.99"],
    );
    match reconcile(
        &[moved],
        None,
        SelectionMode::Manual,
        &current,
        false,
        IpPreference::Ipv4,
    ) {
        Reconcile::Fallback(next) => assert_eq!(next.address.to_string(), "192.168.1.99"),
        other => panic!("expected a fallback, got {other:?}"),
    }
    // No candidate at all: report the loss with the address named.
    match reconcile(
        &[],
        None,
        SelectionMode::Manual,
        &current,
        false,
        IpPreference::Ipv4,
    ) {
        Reconcile::Lost(detail) => {
            assert!(detail.contains("192.168.1.20"), "{detail}");
            assert!(detail.contains("Wi-Fi"), "{detail}");
        }
        other => panic!("expected a loss, got {other:?}"),
    }
}

#[test]
fn manual_mode_rebinds_when_the_index_changes() {
    let current = selection(wifi(), "192.168.1.20");
    let mut renumbered = wifi();
    renumbered.index = 99;
    match reconcile(
        &[renumbered, ethernet()],
        None,
        SelectionMode::Manual,
        &current,
        false,
        IpPreference::Ipv4,
    ) {
        Reconcile::Rebind(next) => assert_eq!(next.interface.index, 99),
        other => panic!("expected a rebind, got {other:?}"),
    }
}

#[test]
fn the_interface_options_mark_the_recommendation() {
    let interfaces = vec![ethernet(), wifi()];
    let options = interface_options(
        &interfaces,
        Some("Wi-Fi"),
        Some("Ethernet"),
        IpPreference::Ipv4,
    );
    assert_eq!(options.len(), 2);
    // The default-route interface comes first in the list, while the
    // recommendation can be a different interface (here a manual pick).
    assert_eq!(options[0].name, "Wi-Fi");
    assert!(options[0].default_route);
    assert!(!options[0].recommended);
    assert_eq!(options[1].name, "Ethernet");
    assert!(options[1].recommended);
    assert!(!options[1].default_route);
    assert_eq!(options[1].kind, "ethernet");
    assert_eq!(options[1].addresses, vec!["10.0.0.5".to_string()]);
}

#[test]
fn the_chooser_lists_down_adapters_after_the_usable_ones() {
    let mut down = interface(
        "Ethernet 2",
        15,
        fluxy_net::interface::InterfaceKind::Ethernet,
        &["169.254.1.1", "192.168.50.5"],
    );
    down.up = false;
    let interfaces = vec![ethernet(), wifi(), down];
    let options = interface_options(&interfaces, Some("Ethernet"), None, IpPreference::Ipv4);
    let names = options.iter().map(|o| o.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, vec!["Ethernet", "Wi-Fi", "Ethernet 2"]);
    let listed = options
        .iter()
        .find(|option| option.name == "Ethernet 2")
        .expect("down adapter in the chooser");
    assert!(!listed.up);
    assert_eq!(listed.addresses, vec!["192.168.50.5".to_string()]);
    let binding = choose_binding(&AppConfig::default(), &interfaces, Some("Ethernet"), None)
        .expect("the automatic pick");
    assert_eq!(binding.selection.interface.name, "Ethernet");
}

#[test]
fn a_manual_binding_uses_the_chosen_address() {
    let config = AppConfig {
        network: fluxy_app::NetworkPreference::manual("Wi-Fi", "192.168.1.20"),
        ..AppConfig::default()
    };
    let binding = choose_binding(&config, &[wifi(), ethernet()], Some("Ethernet"), None)
        .expect("a manual binding");
    assert_eq!(binding.selection.interface.name, "Wi-Fi");
    assert_eq!(binding.selection.address.to_string(), "192.168.1.20");
    assert_eq!(binding.mode, SelectionMode::Manual);
    assert!(!binding.loopback());
    assert_eq!(binding.interface().as_deref(), Some("Wi-Fi"));
}

#[test]
fn a_stale_manual_choice_falls_back_to_automatic_at_startup() {
    let stale = AppConfig {
        network: fluxy_app::NetworkPreference::manual("Ethernet 2", "10.0.0.9"),
        ..AppConfig::default()
    };
    let startup = choose_startup_binding(&stale, &[wifi(), ethernet()], Some("Ethernet"), None)
        .expect("the automatic pick is usable");
    assert!(startup.fell_back);
    assert_eq!(startup.binding.mode, SelectionMode::Auto);
    assert_eq!(startup.binding.selection.interface.name, "Ethernet");
    assert_eq!(startup.binding.selection.address.to_string(), "10.0.0.5");

    // A manual choice that still exists binds as chosen, without a fallback.
    let valid = AppConfig {
        network: fluxy_app::NetworkPreference::manual("Wi-Fi", "192.168.1.20"),
        ..AppConfig::default()
    };
    let startup =
        choose_startup_binding(&valid, &[wifi(), ethernet()], Some("Ethernet"), None).unwrap();
    assert!(!startup.fell_back);
    assert_eq!(startup.binding.mode, SelectionMode::Manual);
    assert_eq!(
        startup.binding.selection.address.to_string(),
        "192.168.1.20"
    );

    // When the table exists but has no usable candidate either, its error is
    // reported instead (an empty table takes the platform-address path).
    let unusable = interface(
        "Wi-Fi",
        12,
        fluxy_net::interface::InterfaceKind::Wireless,
        &[],
    );
    let error = choose_startup_binding(&stale, &[unusable], None, None).expect_err("no address");
    let error: fluxy_core::Error = error.into();
    assert_eq!(error.code_number, 2003);
}

#[test]
fn a_manual_binding_for_a_missing_interface_is_2003() {
    let config = AppConfig {
        network: fluxy_app::NetworkPreference::manual("Ethernet 2", "10.0.0.9"),
        ..AppConfig::default()
    };
    let error = choose_binding(&config, &[wifi()], None, None).expect_err("a missing interface");
    let error: fluxy_core::Error = error.into();
    assert_eq!(error.code_number, 2003);
    assert!(error.message.contains("Ethernet 2"));
}

#[test]
fn an_automatic_binding_follows_the_default_route() {
    let config = AppConfig::default();
    let binding = choose_binding(&config, &[wifi(), ethernet()], Some("Wi-Fi"), None)
        .expect("an automatic binding");
    assert_eq!(binding.selection.interface.name, "Wi-Fi");
    assert_eq!(binding.mode, SelectionMode::Auto);
    assert!(!binding.local_addresses.is_empty());
}

#[test]
fn nearby_peer_address_follows_the_family_preference() {
    let peer = NearbyPeer {
        device_id: Uuid::now_v7(),
        name: "peer".into(),
        platform: "test".into(),
        manufacturer: String::new(),
        model: String::new(),
        os_version: String::new(),
        addresses: vec![
            "fe80::1".parse().unwrap(),
            "192.168.1.20".parse().unwrap(),
            "2001:db8::5".parse().unwrap(),
        ],
        port: 4242,
        cert_fingerprint: [7; 32],
        last_seen_ms: 0,
        interface: Some("test".into()),
        source: DiscoverySource::Mdns,
    };
    assert_eq!(
        peer.socket_addr_for(IpPreference::Ipv4),
        Some(SocketAddr::new("192.168.1.20".parse().unwrap(), 4242))
    );
    assert_eq!(
        peer.socket_addr_for(IpPreference::Ipv6),
        Some(SocketAddr::new("2001:db8::5".parse().unwrap(), 4242))
    );
}

#[test]
fn nearby_peer_never_prefers_loopback() {
    let peer = NearbyPeer {
        device_id: Uuid::now_v7(),
        name: "peer".into(),
        platform: "test".into(),
        manufacturer: String::new(),
        model: String::new(),
        os_version: String::new(),
        addresses: vec!["127.0.0.1".parse().unwrap(), "fd00::2".parse().unwrap()],
        port: 4242,
        cert_fingerprint: [8; 32],
        last_seen_ms: 0,
        interface: Some("test".into()),
        source: DiscoverySource::Mdns,
    };
    assert_eq!(
        peer.socket_addr_for(IpPreference::Ipv4),
        Some(SocketAddr::new("fd00::2".parse().unwrap(), 4242))
    );
}

#[test]
fn mdns_is_preferred_over_the_gateway_fallback() {
    assert!(keeps_mdns(
        Some(DiscoverySource::Mdns),
        DiscoverySource::Gateway
    ));
    assert!(!keeps_mdns(
        Some(DiscoverySource::Gateway),
        DiscoverySource::Mdns
    ));
    assert!(!keeps_mdns(
        Some(DiscoverySource::Gateway),
        DiscoverySource::Gateway
    ));
    assert!(!keeps_mdns(None, DiscoverySource::Gateway));
}
