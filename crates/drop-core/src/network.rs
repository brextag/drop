use std::net::Ipv4Addr;

/// Detects the best local LAN IPv4 address for advertising to nearby Wi-Fi devices.
/// Prefers private RFC 1918 addresses on non-virtual interfaces (192.168.x.x > 10.x.x.x > 172.16-31.x.x).
pub fn detect_local_ipv4() -> Ipv4Addr {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Ipv4Addr::LOCALHOST;
    };

    let mut candidates: Vec<(u8, Ipv4Addr)> = Vec::new();

    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        let std::net::IpAddr::V4(ip) = iface.ip() else {
            continue;
        };
        if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
            continue;
        }

        let name = iface.name.to_lowercase();
        let is_virtual = name.starts_with("docker")
            || name.starts_with("br-")
            || name.starts_with("veth")
            || name.starts_with("virbr")
            || name.starts_with("vboxnet")
            || name.starts_with("vmnet")
            || name.starts_with("tun")
            || name.starts_with("tap")
            || name.starts_with("wg")
            || name.starts_with("utun");

        let octets = ip.octets();
        let score = if is_virtual {
            10
        } else if octets[0] == 192 && octets[1] == 168 {
            100
        } else if octets[0] == 10 {
            90
        } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
            80
        } else {
            40
        };

        // Small boost for common Wi-Fi / Ethernet interface names
        let name_boost = if name.starts_with("en")
            || name.starts_with("wl")
            || name.contains("wi-fi")
            || name.contains("wifi")
            || name.starts_with("eth")
        {
            5
        } else {
            0
        };

        candidates.push((score + name_boost, ip));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates
        .first()
        .map(|(_, ip)| *ip)
        .unwrap_or(Ipv4Addr::LOCALHOST)
}

/// Checks if a socket address is strictly loopback (127.0.0.1 / ::1).
pub fn is_loopback_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback(),
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}
