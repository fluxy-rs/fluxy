//! Reconnect backoff and address-family policy for outbound control sessions.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use getrandom::SysRng;
use rand_core::{Rng, UnwrapErr};

/// Reconnect policy matching the design: base delays of 1s, 2s, 4s, 8s,
/// 15s, then 30s, with up to 20% jitter and a hard 30s cap.
#[derive(Debug, Clone)]
pub struct Backoff {
    attempt: usize,
    jitter: bool,
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

impl Backoff {
    pub fn new() -> Self {
        Self {
            attempt: 0,
            jitter: true,
        }
    }

    /// Deterministic variant used by tests and scripts that need exact delays.
    pub fn deterministic() -> Self {
        Self {
            attempt: 0,
            jitter: false,
        }
    }

    pub fn next_delay(&mut self) -> Duration {
        let seconds = match self.attempt {
            0 => 1,
            1 => 2,
            2 => 4,
            3 => 8,
            4 => 15,
            _ => 30,
        };
        self.attempt = self.attempt.saturating_add(1);
        if !self.jitter {
            return Duration::from_secs(seconds);
        }

        let base_ms = seconds * 1000;
        let span = (base_ms / 5) as u32;
        let mut rng = UnwrapErr(SysRng);
        let offset = i64::from(rng.next_u32() % (span * 2 + 1)) - i64::from(span);
        let millis = (base_ms as i64 + offset).clamp(1, 30_000) as u64;
        Duration::from_millis(millis)
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

/// The local wildcard an outbound session binds: it must match the remote
/// address family, because an IPv4-bound endpoint cannot connect to an IPv6
/// peer.
pub fn client_bind_address(remote: SocketAddr) -> SocketAddr {
    let local_ip: IpAddr = if remote.is_ipv4() {
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    } else {
        IpAddr::V6(Ipv6Addr::UNSPECIFIED)
    };
    SocketAddr::new(local_ip, 0)
}
