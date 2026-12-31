//! Windows-only route for one metadata lookup. Only read the routing table.
//! IP_UNICAST_IF and the source address are set on each new peer socket.
use anyhow::{ensure, Result};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    os::windows::io::AsRawSocket,
    ptr, slice,
};
use tokio::net::{TcpSocket, TcpStream};
use windows_sys::Win32::{
    NetworkManagement::{
        IpHelper::{
            FreeMibTable, GetBestRoute2, GetIfEntry2, GetIpForwardTable2, GetIpInterfaceEntry,
            IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, MIB_IF_ROW2, MIB_IPFORWARD_ROW2,
            MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{
        setsockopt, AF_INET, IPPROTO_IP, IP_UNICAST_IF, SOCKADDR_INET, SOCKET_ERROR,
    },
};

#[derive(Clone, Copy)]
pub(crate) struct Adapter {
    index: u32,
    source: Ipv4Addr,
}

impl Adapter {
    fn socket(self) -> Result<TcpSocket> {
        let socket = TcpSocket::new_v4()?;
        // Winsock expects the interface index in network byte order.
        let index = self.index.to_be_bytes();
        // SAFETY: the socket and four-byte option buffer outlive the call.
        let result = unsafe {
            setsockopt(
                socket.as_raw_socket() as _,
                IPPROTO_IP,
                IP_UNICAST_IF,
                index.as_ptr(),
                index.len() as i32,
            )
        };
        ensure!(result != SOCKET_ERROR, "cannot pin peer socket");
        socket.bind((self.source, 0).into())?;
        Ok(socket)
    }

    pub(crate) async fn connect(self, addr: SocketAddrV4) -> Result<TcpStream> {
        let stream = self.socket()?.connect(addr.into()).await?;
        ensure!(
            stream.local_addr()?.ip() == self.source,
            "unexpected source address"
        );
        Ok(stream)
    }
}

fn physical(nic: &MIB_IF_ROW2) -> bool {
    // The low bit of MIB_IF_ROW2.InterfaceAndOperStatusFlags is HardwareInterface.
    nic.InterfaceAndOperStatusFlags._bitfield & 1 != 0
        && nic.OperStatus == IfOperStatusUp
        && matches!(nic.Type, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211)
}

fn candidate(route: &MIB_IPFORWARD_ROW2) -> Option<(u64, Adapter)> {
    if route.DestinationPrefix.PrefixLength != 0 || route.Loopback || route.InterfaceIndex == 0 {
        return None;
    }
    let mut nic = MIB_IF_ROW2 {
        InterfaceLuid: route.InterfaceLuid,
        ..Default::default()
    };
    let mut ip = MIB_IPINTERFACE_ROW {
        Family: AF_INET,
        InterfaceLuid: route.InterfaceLuid,
        ..Default::default()
    };
    let mut best = MIB_IPFORWARD_ROW2::default();
    let mut source = SOCKADDR_INET::default();
    // SAFETY: all input rows are initialized and local outputs are writable.
    // Query the route to this gateway to get its associated IPv4 address.
    // GetBestRoute2 performs a local lookup without sending a packet.
    unsafe {
        if GetIfEntry2(&mut nic) != 0
            || !physical(&nic)
            || GetIpInterfaceEntry(&mut ip) != 0
            || !ip.Connected
            || ip.DisableDefaultRoutes
            || GetBestRoute2(
                &route.InterfaceLuid,
                0,
                ptr::null(),
                &route.NextHop,
                0,
                &mut best,
                &mut source,
            ) != 0
            || best.InterfaceIndex != route.InterfaceIndex
            || source.si_family != AF_INET
        {
            return None;
        }
        let source = Ipv4Addr::from(source.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes());
        if source.is_unspecified() || source.is_loopback() || source.is_link_local() {
            return None;
        }
        let metric = u64::from(route.Metric) + u64::from(ip.Metric);
        Some((
            metric,
            Adapter {
                index: route.InterfaceIndex,
                source,
            },
        ))
    }
}

struct Routes(*mut MIB_IPFORWARD_TABLE2);
impl Drop for Routes {
    fn drop(&mut self) {
        // SAFETY: this is the original allocation from GetIpForwardTable2.
        unsafe { FreeMibTable(self.0.cast()) }
    }
}

pub(crate) fn select() -> Option<Adapter> {
    let mut table = ptr::null_mut();
    // SAFETY: the API returns NumEntries contiguous rows starting at Table.
    // Use its real offset (including padding) and keep the allocation alive
    // until after copying the selected adapter's index and source address.
    unsafe {
        if GetIpForwardTable2(AF_INET, &mut table) != 0 || table.is_null() {
            return None;
        }
        let _guard = Routes(table);
        let first = ptr::addr_of!((*table).Table).cast::<MIB_IPFORWARD_ROW2>();
        let rows = slice::from_raw_parts(first, (*table).NumEntries as usize);
        rows.iter()
            .filter_map(candidate)
            .min_by_key(|(metric, nic)| (*metric, nic.index))
            .map(|(_, nic)| nic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_virtual_and_disconnected_adapters() {
        let mut nic = MIB_IF_ROW2 {
            Type: IF_TYPE_ETHERNET_CSMACD,
            OperStatus: IfOperStatusUp,
            ..Default::default()
        };
        assert!(!physical(&nic));
        nic.InterfaceAndOperStatusFlags._bitfield = 1;
        assert!(physical(&nic));
        nic.Type = IF_TYPE_IEEE80211;
        assert!(physical(&nic));
        nic.OperStatus = 0;
        assert!(!physical(&nic));
    }

    #[tokio::test]
    #[ignore = "requires a connected physical adapter, sends no packets"]
    async fn binds_physical_interface_without_connecting() {
        use windows_sys::Win32::Networking::WinSock::getsockopt;
        let nic = select().expect("no eligible default route");
        let socket = nic.socket().unwrap();
        assert_eq!(socket.local_addr().unwrap().ip(), nic.source);
        let mut index = [0u8; 4];
        let mut len = index.len() as i32;
        // SAFETY: the output buffer has len bytes and lives through the call.
        let rc = unsafe {
            getsockopt(
                socket.as_raw_socket() as _,
                IPPROTO_IP,
                IP_UNICAST_IF,
                index.as_mut_ptr(),
                &mut len,
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(len, 4);
        // Unlike setsockopt, getsockopt returns the index in host byte order.
        assert_eq!(u32::from_ne_bytes(index), nic.index);
    }
}
