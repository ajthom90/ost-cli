//! Address-family selection for dual-stack hosts ("happy eyeballs", once per host).
//!
//! ureq tries a host's addresses one after another, giving the first a large
//! share of the connect timeout. On a host with AAAA and A records whose IPv6
//! route is dead, every new connection would stall for seconds and depress the
//! measured throughput. Go's dialer races the families instead. Here the race is
//! run once, when the host is resolved, and the winning family is put first.

use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Head start for the resolver's preferred address (RFC 8305 suggests 250 ms).
const HEAD_START: Duration = Duration::from_millis(250);
/// Give up on the race after this long and keep the resolver's order.
const RACE_TIMEOUT: Duration = Duration::from_secs(3);

/// Returns `addrs` with the address family that connects first moved to the
/// front (order within each family is kept). Single-family lists are returned
/// unchanged without connecting.
pub(crate) fn order_addrs(addrs: &[SocketAddr]) -> Vec<SocketAddr> {
    let Some(&first) = addrs.first() else {
        return Vec::new();
    };
    let Some(&other) = addrs.iter().find(|a| a.is_ipv6() != first.is_ipv6()) else {
        return addrs.to_vec();
    };
    let Some(winner_v6) = race(first, other) else {
        return addrs.to_vec();
    };
    let mut ordered: Vec<SocketAddr> = addrs
        .iter()
        .copied()
        .filter(|a| a.is_ipv6() == winner_v6)
        .collect();
    ordered.extend(addrs.iter().copied().filter(|a| a.is_ipv6() != winner_v6));
    ordered
}

/// Races TCP connects to `first` (with a head start) and `second`.
/// Returns whether the IPv6 address won, or `None` if neither connected.
fn race(first: SocketAddr, second: SocketAddr) -> Option<bool> {
    let started = Instant::now();
    let (tx, rx) = mpsc::channel();
    let attempt = |addr: SocketAddr| {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let ok = TcpStream::connect_timeout(&addr, RACE_TIMEOUT).is_ok();
            let _ = tx.send((addr, ok));
        });
    };

    attempt(first);
    let mut pending = 1;
    match rx.recv_timeout(HEAD_START) {
        Ok((addr, true)) => return Some(addr.is_ipv6()),
        Ok((_, false)) => pending -= 1,
        Err(_) => {}
    }
    attempt(second);
    pending += 1;

    while pending > 0 {
        let left = RACE_TIMEOUT.saturating_sub(started.elapsed());
        match rx.recv_timeout(left) {
            Ok((addr, true)) => return Some(addr.is_ipv6()),
            Ok((_, false)) => pending -= 1,
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn closed_port(bind: &str) -> Option<u16> {
        Some(TcpListener::bind(bind).ok()?.local_addr().ok()?.port())
    }

    #[test]
    fn single_family_unchanged() {
        let a: Vec<SocketAddr> = vec![
            "127.0.0.1:1".parse().unwrap(),
            "127.0.0.2:1".parse().unwrap(),
        ];
        assert_eq!(order_addrs(&a), a);
        assert!(order_addrs(&[]).is_empty());
    }

    #[test]
    fn dead_ipv6_moves_ipv4_first() {
        let Some(v6_port) = closed_port("[::1]:0") else {
            eprintln!("no IPv6 loopback; skipping");
            return;
        };
        let v4 = TcpListener::bind("127.0.0.1:0").unwrap();
        let v4_addr = v4.local_addr().unwrap();
        let v6_addr: SocketAddr = format!("[::1]:{v6_port}").parse().unwrap();
        let ordered = order_addrs(&[v6_addr, v4_addr]);
        assert_eq!(ordered, vec![v4_addr, v6_addr]);
    }

    #[test]
    fn unreachable_ipv4_keeps_working_ipv6_first_quickly() {
        let Ok(v6) = TcpListener::bind("[::1]:0") else {
            eprintln!("no IPv6 loopback; skipping");
            return;
        };
        let v6_addr = v6.local_addr().unwrap();
        // TEST-NET-1 (RFC 5737): never routable, so the connect hangs or fails.
        let v4_addr: SocketAddr = "192.0.2.1:9".parse().unwrap();
        let t = Instant::now();
        let ordered = order_addrs(&[v4_addr, v6_addr]);
        assert_eq!(ordered, vec![v6_addr, v4_addr]);
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    }

    #[test]
    fn nothing_connects_keeps_order() {
        let (Some(p4), Some(p6)) = (closed_port("127.0.0.1:0"), closed_port("[::1]:0")) else {
            return;
        };
        let a: Vec<SocketAddr> = vec![
            format!("[::1]:{p6}").parse().unwrap(),
            format!("127.0.0.1:{p4}").parse().unwrap(),
        ];
        assert_eq!(order_addrs(&a), a);
    }
}
