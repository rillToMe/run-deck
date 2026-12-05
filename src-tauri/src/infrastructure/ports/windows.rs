use std::{
    ffi::c_void,
    io,
    mem::{offset_of, size_of},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    os::windows::io::AsRawSocket,
};

use crate::domain::ListenPort;
use socket2::Socket;
use windows_sys::Win32::Networking::WinSock::{
    SO_EXCLUSIVEADDRUSE, SOCKET_ERROR, SOL_SOCKET, WSAGetLastError, setsockopt,
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NOT_SUPPORTED},
    NetworkManagement::IpHelper::{
        GetTcp6Table, GetTcpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW, MIB_TCP6TABLE, MIB_TCPROW_LH,
        MIB_TCPTABLE,
    },
};

pub(super) fn require_exclusive_bind(socket: &Socket) -> io::Result<()> {
    let enabled = 1_i32;
    let handle = usize::try_from(socket.as_raw_socket()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Socket handle exceeds the platform range",
        )
    })?;
    let result = unsafe {
        setsockopt(
            handle,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&enabled as *const i32).cast(),
            size_of::<i32>() as i32,
        )
    };
    if result == SOCKET_ERROR {
        Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }))
    } else {
        Ok(())
    }
}

pub(super) fn listening_ports() -> io::Result<Vec<ListenPort>> {
    let ipv4 = read_table(|buffer, size| unsafe { GetTcpTable(buffer.cast(), size, 0) })?;
    let ipv6 = read_table(|buffer, size| unsafe { GetTcp6Table(buffer.cast(), size, 0) })?;
    let mut listeners = Vec::new();
    for row in rows(
        &ipv4,
        size_of::<MIB_TCPROW_LH>(),
        offset_of!(MIB_TCPTABLE, table),
    )? {
        if number_at(row, offset_of!(MIB_TCPROW_LH, Anonymous))? == MIB_TCP_STATE_LISTEN as u32 {
            listeners.push(ListenPort {
                host: IpAddr::V4(Ipv4Addr::from(
                    number_at(row, offset_of!(MIB_TCPROW_LH, dwLocalAddr))?.to_ne_bytes(),
                )),
                port: u16::from_be(number_at(row, offset_of!(MIB_TCPROW_LH, dwLocalPort))? as u16),
            });
        }
    }
    for row in rows(
        &ipv6,
        size_of::<MIB_TCP6ROW>(),
        offset_of!(MIB_TCP6TABLE, table),
    )? {
        if number_at(row, offset_of!(MIB_TCP6ROW, State))? == MIB_TCP_STATE_LISTEN as u32 {
            let mut address = [0; 16];
            let offset = offset_of!(MIB_TCP6ROW, LocalAddr);
            address.copy_from_slice(row.get(offset..offset + 16).ok_or_else(invalid_table)?);
            listeners.push(ListenPort {
                host: IpAddr::V6(Ipv6Addr::from(address)),
                port: u16::from_be(number_at(row, offset_of!(MIB_TCP6ROW, dwLocalPort))? as u16),
            });
        }
    }
    Ok(listeners)
}

fn read_table(read: impl Fn(*mut c_void, &mut u32) -> u32) -> io::Result<Vec<u8>> {
    let mut size = 0_u32;
    for _ in 0..4 {
        if size > 4 * 1024 * 1024 {
            return Err(invalid_table());
        }
        // MIB output requires aligned storage even when the requested byte count changes.
        let mut storage = vec![0_u64; (size as usize).div_ceil(size_of::<u64>())];
        let mut written = (storage.len() * size_of::<u64>()) as u32;
        let buffer = if storage.is_empty() {
            std::ptr::null_mut()
        } else {
            storage.as_mut_ptr().cast()
        };
        let result = read(buffer, &mut written);
        if result == ERROR_INSUFFICIENT_BUFFER {
            size = written;
            continue;
        }
        if result == ERROR_NOT_SUPPORTED {
            return Ok(vec![0; size_of::<u32>()]);
        }
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        if written as usize > storage.len() * size_of::<u64>() {
            return Err(invalid_table());
        }
        return Ok(storage
            .into_iter()
            .flat_map(u64::to_ne_bytes)
            .take(written as usize)
            .collect());
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "TCP listener table changed during inspection",
    ))
}

fn rows(bytes: &[u8], width: usize, offset: usize) -> io::Result<impl Iterator<Item = &[u8]>> {
    let count = number_at(bytes, 0)? as usize;
    let end = count
        .checked_mul(width)
        .and_then(|length| offset.checked_add(length))
        .ok_or_else(invalid_table)?;
    Ok(bytes
        .get(offset..end)
        .ok_or_else(invalid_table)?
        .chunks_exact(width))
}

fn number_at(bytes: &[u8], offset: usize) -> io::Result<u32> {
    let value = bytes
        .get(offset..offset + 4)
        .and_then(|value| value.try_into().ok())
        .ok_or_else(invalid_table)?;
    Ok(u32::from_ne_bytes(value))
}

fn invalid_table() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "TCP listener table exceeded its validated bounds",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listener_table_rejects_oversized_and_truncated_results() {
        assert!(
            read_table(|_, size| {
                *size = 4 * 1024 * 1024 + 1;
                ERROR_INSUFFICIENT_BUFFER
            })
            .is_err()
        );
        assert!(rows(&[0, 0, 0], 20, 4).is_err());
        assert!(rows(&1_u32.to_ne_bytes(), 20, 4).is_err());
        assert!(rows(&u32::MAX.to_ne_bytes(), 20, 4).is_err());
        assert_eq!(
            rows(&0_u32.to_ne_bytes(), 20, 4)
                .expect("empty table")
                .count(),
            0
        );
    }
}
