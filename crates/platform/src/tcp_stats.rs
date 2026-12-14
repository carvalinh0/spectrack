//! The extended statistics Windows keeps per TCP connection (RFC 4898),
//! for the game's connections found in the system's TCP table by their
//! owning process: nothing is asked of the game itself. Collection is off
//! by default; turning it on per connection needs administrator rights.

use spectrack_core::reading::Support;
use spectrack_core::tcp::{ConnectionId, TcpConnection};
use std::collections::HashSet;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetPerTcp6ConnectionEStats, GetPerTcpConnectionEStats,
    MIB_TCP_STATE_ESTAB, MIB_TCP6ROW, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_LH, MIB_TCPROW_OWNER_PID,
    SetPerTcp6ConnectionEStats, SetPerTcpConnectionEStats, TCP_ESTATS_DATA_ROD_v0,
    TCP_ESTATS_DATA_RW_v0, TCP_ESTATS_PATH_ROD_v0, TCP_ESTATS_PATH_RW_v0, TCP_ESTATS_TYPE,
    TCP_TABLE_OWNER_PID_CONNECTIONS, TcpConnectionEstatsData, TcpConnectionEstatsPath,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6, IN6_ADDR, IN6_ADDR_0};

/// Remembers which connections have collection on, so it is turned on once.
#[derive(Default)]
pub struct TcpStats {
    enabled: HashSet<ConnectionId>,
}

/// A connection's row, in the form its statistics calls take.
enum Row {
    V4(MIB_TCPROW_LH),
    V6(MIB_TCP6ROW),
}

impl TcpStats {
    /// The game's established connections to other machines.
    pub fn read(&mut self, game: u32) -> Result<Vec<TcpConnection>, Support> {
        let mut rows = v4_rows(game);
        rows.extend(v6_rows(game));
        self.enabled
            .retain(|id| rows.iter().any(|(row_id, _)| row_id == id));
        let mut connections = Vec::new();
        for (id, row) in rows {
            if self.enabled.insert(id) {
                enable(&row)?;
            }
            connections.extend(statistics(id, &row));
        }
        Ok(connections)
    }
}

fn v4_rows(game: u32) -> Vec<(ConnectionId, Row)> {
    table::<MIB_TCPROW_OWNER_PID>(AF_INET)
        .into_iter()
        .filter(|r| r.dwOwningPid == game && r.dwState == MIB_TCP_STATE_ESTAB as u32)
        // 127.0.0.0/8 is this machine, as the first byte in network order.
        .filter(|r| r.dwRemoteAddr & 0xFF != 127)
        .map(|r| {
            let mapped = |address: u32| 0xFFFF_0000_0000 | u128::from(u32::from_be(address));
            let id = (
                mapped(r.dwLocalAddr),
                r.dwLocalPort as u16,
                mapped(r.dwRemoteAddr),
                r.dwRemotePort as u16,
            );
            let mut row = MIB_TCPROW_LH {
                dwLocalAddr: r.dwLocalAddr,
                dwLocalPort: r.dwLocalPort,
                dwRemoteAddr: r.dwRemoteAddr,
                dwRemotePort: r.dwRemotePort,
                ..Default::default()
            };
            row.Anonymous.State = MIB_TCP_STATE_ESTAB;
            (id, Row::V4(row))
        })
        .collect()
}

fn v6_rows(game: u32) -> Vec<(ConnectionId, Row)> {
    table::<MIB_TCP6ROW_OWNER_PID>(AF_INET6)
        .into_iter()
        .filter(|r| r.dwOwningPid == game && r.dwState == MIB_TCP_STATE_ESTAB as u32)
        .filter(|r| u128::from_be_bytes(r.ucRemoteAddr) != 1)
        .map(|r| {
            let id = (
                u128::from_be_bytes(r.ucLocalAddr),
                r.dwLocalPort as u16,
                u128::from_be_bytes(r.ucRemoteAddr),
                r.dwRemotePort as u16,
            );
            let address = |bytes: [u8; 16]| IN6_ADDR {
                u: IN6_ADDR_0 { Byte: bytes },
            };
            let row = MIB_TCP6ROW {
                State: MIB_TCP_STATE_ESTAB,
                LocalAddr: address(r.ucLocalAddr),
                dwLocalScopeId: r.dwLocalScopeId,
                dwLocalPort: r.dwLocalPort,
                RemoteAddr: address(r.ucRemoteAddr),
                dwRemoteScopeId: r.dwRemoteScopeId,
                dwRemotePort: r.dwRemotePort,
            };
            (id, Row::V6(row))
        })
        .collect()
}

/// The system's TCP connections of one address family, with their owners.
/// The table is a count followed by rows of `T`.
fn table<T: Copy>(family: u16) -> Vec<T> {
    let call = |buffer: *mut u32, size: &mut u32| {
        // SAFETY: `buffer` holds `size` bytes, or is null to ask the size.
        unsafe {
            GetExtendedTcpTable(
                buffer.cast(),
                size,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        }
    };
    let Some(buffer) = filled(call) else {
        return Vec::new();
    };
    let count = buffer[0] as usize;
    let rows = buffer[1..].as_ptr().cast::<T>();
    let room = (buffer.len() - 1) * 4 / size_of::<T>();
    // SAFETY: Windows wrote `count` rows of `T` after the count; `room`
    // bounds them by the buffer, and the rows are plain data.
    (0..count.min(room))
        .map(|i| unsafe { rows.add(i).read_unaligned() })
        .collect()
}

/// Connections opened since the size was asked can outgrow it: an empty
/// table would turn collection off and on again and drop the last
/// interval's numbers, so the call is tried again at the size it gives.
const TABLE_ATTEMPTS: usize = 3;

/// The table `call` fills, in u32 words, which keep the rows aligned.
/// `call` takes a buffer and its size in bytes, as `GetExtendedTcpTable`.
fn filled(mut call: impl FnMut(*mut u32, &mut u32) -> u32) -> Option<Vec<u32>> {
    let mut size = 0;
    if call(null_mut(), &mut size) != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }
    for _ in 0..TABLE_ATTEMPTS {
        let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
        match call(buffer.as_mut_ptr(), &mut size) {
            NO_ERROR => return Some(buffer),
            ERROR_INSUFFICIENT_BUFFER => {}
            _ => return None,
        }
    }
    None
}

fn enable(row: &Row) -> Result<(), Support> {
    let path = TCP_ESTATS_PATH_RW_v0 {
        EnableCollection: 1,
    };
    let data = TCP_ESTATS_DATA_RW_v0 {
        EnableCollection: 1,
    };
    for (kind, rw, size) in [
        (
            TcpConnectionEstatsPath,
            (&raw const path).cast(),
            size_of_val(&path),
        ),
        (
            TcpConnectionEstatsData,
            (&raw const data).cast(),
            size_of_val(&data),
        ),
    ] {
        // SAFETY: `rw` points to the read-write structure of `kind`, which
        // outlives the call.
        let status = unsafe {
            match row {
                Row::V4(row) => SetPerTcpConnectionEStats(row, kind, rw, 0, size as u32, 0),
                Row::V6(row) => SetPerTcp6ConnectionEStats(row, kind, rw, 0, size as u32, 0),
            }
        };
        match status {
            NO_ERROR => {}
            ERROR_ACCESS_DENIED => return Err(Support::NeedsAdmin),
            // The connection closed meanwhile.
            _ => return Ok(()),
        }
    }
    Ok(())
}

/// `None` when the connection closed or its statistics are not on yet.
fn statistics(id: ConnectionId, row: &Row) -> Option<TcpConnection> {
    let mut path = TCP_ESTATS_PATH_ROD_v0::default();
    let mut data = TCP_ESTATS_DATA_ROD_v0::default();
    read(
        row,
        TcpConnectionEstatsPath,
        (&raw mut path).cast(),
        size_of_val(&path),
    )?;
    read(
        row,
        TcpConnectionEstatsData,
        (&raw mut data).cast(),
        size_of_val(&data),
    )?;
    Some(TcpConnection {
        id,
        smoothed_rtt_ms: path.SmoothedRtt,
        rtt_variance_ms: path.RttVar,
        segments_sent: data.DataSegsOut,
        retransmitted: u64::from(path.PktsRetrans),
    })
}

fn read(row: &Row, kind: TCP_ESTATS_TYPE, rod: *mut u8, size: usize) -> Option<()> {
    let none = null_mut();
    // SAFETY: `rod` points to the read-only dynamic structure of `kind`,
    // `size` bytes long; the other parts are not asked for.
    let status = unsafe {
        match row {
            Row::V4(row) => {
                GetPerTcpConnectionEStats(row, kind, none, 0, 0, none, 0, 0, rod, 0, size as u32)
            }
            Row::V6(row) => {
                GetPerTcp6ConnectionEStats(row, kind, none, 0, 0, none, 0, 0, rod, 0, size as u32)
            }
        }
    };
    (status == NO_ERROR).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_that_grew_meanwhile_is_read_again_at_its_new_size() {
        // Asked: 8 bytes; by the first read, a connection more needs 12.
        let mut sizes = [8, 12, 12].into_iter();
        let call = |buffer: *mut u32, size: &mut u32| {
            let needed = sizes.next().unwrap();
            if buffer.is_null() || *size < needed {
                *size = needed;
                return ERROR_INSUFFICIENT_BUFFER;
            }
            // SAFETY: the buffer holds `size` bytes, at least one word.
            unsafe { *buffer = 2 };
            NO_ERROR
        };
        assert_eq!(
            filled(call).map(|words| (words[0], words.len())),
            Some((2, 3))
        );
    }
}
