//! The network widget's ping: how long the internet takes to answer, for gamers.
//!
//! No ICMP (that needs a raw socket, so administrator rights, or a helper program): opening a
//! TCP connection takes exactly one round trip (SYN out, SYN-ACK back), the number `ping`
//! shows. Measured 2026-12-14 on the dev PC: 14 ms over TCP, 14 ms with `ping 1.1.1.1`.
//!
//! Only the few fixed public resolvers below are ever contacted, never an address from the
//! page; nothing is sent over the connection, it is closed as soon as it stands. A page that
//! asks too often gets the last measurement again instead of new connections.

use std::net::{Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

type CommandResult<T> = Result<T, String>;

/// Longer than this counts as no answer (a lost packet, for a gamer).
const TIMEOUT: Duration = Duration::from_millis(1500);
/// Asked again sooner than this: the last measurement.
const MIN_GAP: Duration = Duration::from_millis(900);

/// Who is asked: (name shown, address, port). Anycast servers, so the nearest site answers;
/// port 443 is open on all three (and isn't blocked where a game would play).
const HOSTS: &[(&str, [u8; 4], u16)] = &[("Cloudflare", [1, 1, 1, 1], 443), ("Google", [8, 8, 8, 8], 443), ("Quad9", [9, 9, 9, 9], 443)];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PingHost {
    name: &'static str,
    address: String,
    /// Round trip in ms (one decimal); `None`: no answer within the timeout.
    ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    /// The fastest answer: the latency to the internet. `None`: nobody answered (offline).
    best_ms: Option<f64>,
    hosts: Vec<PingHost>,
    /// When it was measured (Unix ms).
    at_ms: u64,
}

/// The fastest of the answers.
pub fn best_of(hosts: &[PingHost]) -> Option<f64> {
    hosts.iter().filter_map(|host| host.ms).min_by(f64::total_cmp)
}

/// One round trip to `address`: the time a TCP connection takes to open.
fn round_trip(address: SocketAddr, timeout: Duration) -> Option<f64> {
    let started = Instant::now();
    let stream = TcpStream::connect_timeout(&address, timeout).ok()?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let _ = stream.shutdown(Shutdown::Both);
    Some((ms * 10.0).round() / 10.0)
}

/// Asks every host at once (so it never takes longer than the timeout).
fn measure() -> PingResult {
    let hosts: Vec<PingHost> = std::thread::scope(|scope| {
        let asking: Vec<_> = HOSTS
            .iter()
            .map(|&(name, ip, port)| {
                let address = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(ip), port));
                (name, address, scope.spawn(move || round_trip(address, TIMEOUT)))
            })
            .collect();
        asking.into_iter().map(|(name, address, answer)| PingHost { name, address: address.ip().to_string(), ms: answer.join().ok().flatten() }).collect()
    });
    let at_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    PingResult { best_ms: best_of(&hosts), hosts, at_ms }
}

type Kept = Mutex<Option<(Instant, PingResult)>>;
static LAST: Kept = Mutex::new(None);

/// A fresh measurement, or the one kept in `last` when it is younger than `MIN_GAP`.
fn fresh_or_kept(last: &Kept, measure: impl FnOnce() -> PingResult) -> PingResult {
    if let Some((at, result)) = last.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        if at.elapsed() < MIN_GAP {
            return result.clone();
        }
    }
    let result = measure();
    *last.lock().unwrap_or_else(|p| p.into_inner()) = Some((Instant::now(), result.clone()));
    result
}

/// The latency to the internet now (the dock's network widget).
#[tauri::command]
pub async fn dock_ping<R: Runtime>(window: WebviewWindow<R>) -> CommandResult<PingResult> {
    crate::dock::only_dock(&window)?;
    tauri::async_runtime::spawn_blocking(|| fresh_or_kept(&LAST, measure)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fastest_answer_counts_and_silence_is_none() {
        let host = |ms: Option<f64>| PingHost { name: "x", address: "1.1.1.1".into(), ms };
        assert_eq!(best_of(&[host(Some(23.4)), host(None), host(Some(14.2))]), Some(14.2));
        assert_eq!(best_of(&[host(None), host(None)]), None);
        assert_eq!(best_of(&[]), None);
    }

    #[test]
    fn a_closed_port_is_no_answer_and_quick() {
        // Nothing listens on port 9 of this PC: refused at once, never a number.
        let started = Instant::now();
        assert_eq!(round_trip(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9)), Duration::from_millis(300)), None);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn asking_twice_quickly_measures_once() {
        let kept: Kept = Mutex::new(None);
        let mut measured = 0;
        let fake = |ms: f64| PingResult { best_ms: Some(ms), hosts: Vec::new(), at_ms: 1 };
        let first = fresh_or_kept(&kept, || {
            measured += 1;
            fake(12.0)
        });
        let second = fresh_or_kept(&kept, || {
            measured += 1;
            fake(99.0)
        });
        assert_eq!(measured, 1, "the second ask within MIN_GAP opens no connections");
        assert_eq!(first, second);
    }

    /// Against the real internet: `cargo test --offline --lib dock::ping -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ping_live() {
        let result = measure();
        eprintln!("{result:#?}");
        assert!(result.best_ms.is_some_and(|ms| ms > 0.0 && ms < 1500.0));
    }
}
