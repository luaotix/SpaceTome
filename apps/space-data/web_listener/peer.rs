//! Match the browser's end of the accepted loopback connection, not the
//! listening process or a standalone port. Fail closed on ambiguity.
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
    NetworkManagement::IpHelper::*,
    Networking::WinSock::AF_INET,
};

fn matches_endpoint(ip: u32, port: u32, addr: SocketAddrV4) -> bool {
    ip == u32::from_ne_bytes(addr.ip().octets()) && u16::from_be(port as u16) == addr.port()
}

fn owner(rows: &[MIB_TCPROW_OWNER_PID], local: SocketAddrV4, client: SocketAddrV4) -> Option<u32> {
    let mut found = rows.iter().filter(|row| {
        row.dwState == MIB_TCP_STATE_ESTAB as u32
            && matches_endpoint(row.dwLocalAddr, row.dwLocalPort, client)
            && matches_endpoint(row.dwRemoteAddr, row.dwRemotePort, local)
    });
    let pid = found.next()?.dwOwningPid;
    (pid != 0 && found.next().is_none()).then_some(pid)
}

fn connection(local: SocketAddrV4, client: SocketAddrV4) -> Option<u32> {
    // The IPv4 table uses DWORD alignment. Start with space for typical
    // desktop usage and allow for connection churn between calls.
    let mut size = 32 * 1024u32;
    for _ in 0..4 {
        if !(4..=16 * 1024 * 1024).contains(&size) {
            return None;
        }
        let mut data = vec![0u32; size.div_ceil(4) as usize];
        // SAFETY: the aligned buffer has at least 'size' writable bytes.
        let status = unsafe {
            GetExtendedTcpTable(
                data.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            size = size.checked_add(4096)?;
            continue;
        }
        if status != NO_ERROR {
            return None;
        }
        let count = data[0] as usize;
        let offset = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
        let bytes = count.checked_mul(std::mem::size_of::<MIB_TCPROW_OWNER_PID>())?;
        if offset.checked_add(bytes)? > std::mem::size_of_val(data.as_slice()) {
            return None;
        }
        // SAFETY: each row consists only of DWORDs, the offset is from the
        // Windows ABI, and the declared row count fits in this initialized buffer.
        let rows = unsafe {
            std::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(offset).cast(), count)
        };
        return owner(rows, local, client);
    }
    None
}
pub(super) fn allowed(local: SocketAddr, client: SocketAddr) -> bool {
    let (SocketAddr::V4(server), SocketAddr::V4(peer)) = (local, client) else {
        return false;
    };
    if *server.ip() != Ipv4Addr::LOCALHOST || *peer.ip() != Ipv4Addr::LOCALHOST {
        return false;
    }
    connection(server, peer)
        .is_some_and(|pid| space_platform::pipe::verify_local_process(pid).is_ok())
}

#[test]
fn verify_exact_live_pair_and_reject_ambiguous_or_stale_rows() -> std::io::Result<()> {
    let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let client = std::net::TcpStream::connect(listener.local_addr()?)?;
    let (server, other) = listener.accept()?;
    assert!(allowed(server.local_addr()?, other));
    assert!(!allowed(server.local_addr()?, server.local_addr()?));
    assert!(space_platform::pipe::verify_local_process(0).is_err());
    let SocketAddr::V4(local) = server.local_addr()? else {
        unreachable!()
    };
    let SocketAddr::V4(peer) = client.local_addr()? else {
        unreachable!()
    };
    let mut row = MIB_TCPROW_OWNER_PID {
        dwState: MIB_TCP_STATE_ESTAB as u32,
        dwLocalAddr: u32::from_ne_bytes(peer.ip().octets()),
        dwLocalPort: peer.port().to_be() as u32,
        dwRemoteAddr: u32::from_ne_bytes(local.ip().octets()),
        dwRemotePort: local.port().to_be() as u32,
        dwOwningPid: 1234,
    };
    assert_eq!(owner(&[row], local, peer), Some(1234));
    assert_eq!(owner(&[row, row], local, peer), None);
    assert_eq!(owner(&[row], peer, local), None);
    row.dwState = MIB_TCP_STATE_TIME_WAIT as u32;
    assert_eq!(owner(&[row], local, peer), None);
    Ok(())
}
