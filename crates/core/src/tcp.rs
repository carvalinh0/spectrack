//! The game's ping, jitter and loss from the statistics Windows keeps per
//! TCP connection. Only TCP: most online games play over UDP, whose round
//! trip cannot be measured without capturing packets, so those show `—`.

use crate::reading::{Component, Metric, Reading, Support, Value};

/// Local and remote address and port; IPv4 addresses are mapped into IPv6.
pub type ConnectionId = (u128, u16, u128, u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpConnection {
    pub id: ConnectionId,
    /// Windows' smoothed round-trip time, in ms.
    pub smoothed_rtt_ms: u32,
    /// How much the round trip varies, in ms.
    pub rtt_variance_ms: u32,
    /// Data segments sent since the statistics were turned on.
    pub segments_sent: u64,
    pub retransmitted: u64,
}

/// `now` is `Err` when the statistics cannot be read; `before` is the last
/// read, for the loss since then.
pub fn readings(
    component: Component,
    now: Result<&[TcpConnection], Support>,
    before: &[TcpConnection],
) -> Vec<Reading> {
    let (support, values) = match now {
        Err(support) => (support, None),
        Ok(connections) => (Support::Yes, busiest(connections, before)),
    };
    let value = |pick: fn(&Busiest) -> f32| values.as_ref().map(|v| Value::Number(pick(v)));
    [
        (Metric::Ping, value(|v| v.ping)),
        (Metric::Jitter, value(|v| v.jitter)),
        (Metric::PacketLoss, value(|v| v.loss)),
    ]
    .into_iter()
    .map(|(metric, value)| Reading {
        component,
        metric,
        support,
        value,
        history: Vec::new(),
    })
    .collect()
}

struct Busiest {
    ping: f32,
    jitter: f32,
    /// Segments sent again over segments sent since the last read, in
    /// percent.
    loss: f32,
}

/// The game's server is taken to be the connection that sent the most
/// since the last read; launchers and telemetry keep idle ones open.
fn busiest(connections: &[TcpConnection], before: &[TcpConnection]) -> Option<Busiest> {
    let delta = |c: &TcpConnection| {
        let old = before.iter().find(|b| b.id == c.id);
        let sent = c.segments_sent - old.map_or(0, |b| b.segments_sent.min(c.segments_sent));
        let again = c.retransmitted - old.map_or(0, |b| b.retransmitted.min(c.retransmitted));
        (sent, again)
    };
    let connection = connections
        .iter()
        .max_by_key(|c| (delta(c).0, c.segments_sent))?;
    let (sent, again) = delta(connection);
    let loss = match sent {
        0 => 0.0,
        _ => (again as f64 * 100.0 / sent as f64) as f32,
    };
    Some(Busiest {
        ping: connection.smoothed_rtt_ms as f32,
        jitter: connection.rtt_variance_ms as f32,
        loss,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::Kind;

    const NET: Component = Component::first(Kind::Network);

    fn connection(port: u16, rtt: u32, sent: u64, again: u64) -> TcpConnection {
        TcpConnection {
            id: (1, port, 2, 443),
            smoothed_rtt_ms: rtt,
            rtt_variance_ms: rtt / 4,
            segments_sent: sent,
            retransmitted: again,
        }
    }

    fn values(readings: &[Reading]) -> Vec<Option<Value>> {
        readings.iter().map(|r| r.value.clone()).collect()
    }

    #[test]
    fn the_connection_that_sent_most_since_the_last_read_is_the_game_server() {
        let before = [
            connection(5000, 20, 10_000, 3),
            connection(5001, 80, 100, 0),
        ];
        // The launcher's connection has sent more in all, the server more
        // since the last read.
        let now = [
            connection(5000, 20, 10_010, 3),
            connection(5001, 80, 300, 2),
        ];
        let r = readings(NET, Ok(&now), &before);
        let n = |v: f32| Some(Value::Number(v));
        assert_eq!(values(&r), [n(80.0), n(20.0), n(1.0)]);
        assert!(r.iter().all(|r| r.support == Support::Yes));
    }

    #[test]
    fn a_new_connection_counts_from_zero_and_an_idle_one_loses_nothing() {
        let now = [connection(6000, 40, 50, 1)];
        let n = |v: f32| Some(Value::Number(v));
        assert_eq!(
            values(&readings(NET, Ok(&now), &[])),
            [n(40.0), n(10.0), n(2.0)]
        );
        assert_eq!(
            values(&readings(NET, Ok(&now), &now)),
            [n(40.0), n(10.0), n(0.0)]
        );
    }

    #[test]
    fn without_a_tcp_connection_the_values_are_empty() {
        let r = readings(NET, Ok(&[]), &[]);
        assert_eq!(values(&r), [None, None, None]);
        let r = readings(NET, Err(Support::NeedsAdmin), &[]);
        assert!(r.iter().all(|r| r.support == Support::NeedsAdmin));
    }
}
