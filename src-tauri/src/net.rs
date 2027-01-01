use std::net::SocketAddrV4;
use tokio::net::TcpStream;

// Only peer handshakes use this route. DNS, DHT and trackers always use
// the OS route. Never retry a failed direct socket on another interface.
#[derive(Clone, Copy)]
pub(crate) enum PeerRoute {
    System,
    #[cfg(windows)]
    Direct(crate::direct::Adapter),
    #[cfg(target_os = "android")]
    Direct(crate::android_direct::Adapter),
}

impl PeerRoute {
    pub(crate) fn direct() -> Result<Self, &'static str> {
        if cfg!(any(test, feature = "local-fixtures")) {
            return Err("本地测试模式不支持直连");
        }
        #[cfg(windows)]
        {
            crate::direct::select()
                .map(Self::Direct)
                .ok_or("找不到可直连的物理网卡，请检查 Wi-Fi 或有线网络后重试")
        }
        #[cfg(target_os = "android")]
        {
            crate::android_direct::select().map(Self::Direct)
        }
        #[cfg(not(any(windows, target_os = "android")))]
        Err("当前平台不支持直连")
    }

    pub(crate) async fn connect(self, addr: SocketAddrV4) -> anyhow::Result<TcpStream> {
        anyhow::ensure!(allowed(addr), "blocked destination");
        match self {
            Self::System => Ok(TcpStream::connect(addr).await?),
            #[cfg(any(windows, target_os = "android"))]
            Self::Direct(adapter) => adapter.connect(addr).await,
        }
    }
}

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
    fn no_physical_adapters_in_loopback_tests() {
        assert!(PeerRoute::direct().is_err());
    }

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
