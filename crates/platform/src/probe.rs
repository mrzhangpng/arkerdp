use rdp_core::{ConnectionProfile, HostStatus, LatencyState, model::unix_now};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct ProbeUpdate {
    pub profile_id: String,
    pub status: HostStatus,
}

/// Probes a batch of RDP hosts concurrently off the UI thread with bounded workers.
pub fn spawn_batch_probe(
    targets: Vec<(String, String, u16)>,
    timeout_ms: u64,
) -> mpsc::Receiver<ProbeUpdate> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let workers = 8usize;
        for chunk in targets.chunks(workers) {
            let mut handles = Vec::with_capacity(chunk.len());
            for (id, host, port) in chunk.iter().cloned() {
                let tx = tx.clone();
                handles.push(thread::spawn(move || {
                    let latency = probe_tcp(&host, port, Duration::from_millis(timeout_ms));
                    let _ = tx.send(ProbeUpdate {
                        profile_id: id,
                        status: HostStatus {
                            latency,
                            checked_at_unix: Some(unix_now()),
                        },
                    });
                }));
            }
            for h in handles {
                let _ = h.join();
            }
        }
    });
    rx
}

pub fn probe_targets_from_profiles(profiles: &[ConnectionProfile]) -> Vec<(String, String, u16)> {
    profiles
        .iter()
        .filter(|p| !p.host.trim().is_empty())
        .map(|p| (p.id.clone(), p.host.trim().to_owned(), p.port))
        .collect()
}

pub fn probe_tcp(host: &str, port: u16, timeout: Duration) -> LatencyState {
    let addr_str = format!("{host}:{port}");
    let Ok(addrs) = addr_str.to_socket_addrs() else {
        return LatencyState::Offline;
    };
    for addr in addrs {
        let start = Instant::now();
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            let ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            return LatencyState::Online(ms.max(1));
        }
    }
    LatencyState::Offline
}
