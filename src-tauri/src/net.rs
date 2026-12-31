use std::net::SocketAddrV4;

// Magnet links, DNS answers, DHT replies and tracker results are all untrusted.
// Apply the same policy to the actual destination of every socket.
pub(crate) fn allowed(addr: SocketAddrV4) -> bool {
    let ip = addr.ip();
    if addr.port() == 0 {
        return false;
    }
    if cfg!(any(test, feature = "local-fixtures")) {
        return ip.is_loopback();
    }
    public(*ip)
}

// TUN resolvers can map public names into 198.18.0.0/16. Only honor that
// mapping for DNS results, never for peer referrals or literal IP addresses.
pub(crate) fn dns_destination(addr: SocketAddrV4) -> bool {
    allowed(addr)
        || (!cfg!(any(test, feature = "local-fixtures"))
            && addr.port() != 0
            && matches!(addr.ip().octets(), [198, 18, _, _]))
}

fn public(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !ip.is_private()
        && !ip.is_link_local()
        && !ip.is_loopback()
        && !ip.is_documentation()
        && a != 0
        && a < 224
        && !matches!(
            (a, b, c),
            (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_local_and_reserved_destinations() {
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.18.0.1",
            "192.168.1.1",
            "192.0.2.1",
            "198.18.0.2",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(!public(ip.parse().unwrap()));
        }
        assert!(public("1.1.1.1".parse().unwrap()));
        assert!(!allowed("127.0.0.1:0".parse().unwrap()));
        assert!(!allowed("1.1.1.1:8080".parse().unwrap()));
    }
}
