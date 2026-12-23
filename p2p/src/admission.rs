//! Fail-fast per-class reservations. Hold the returned permit until all buffers drop.
use crate::PeerId;
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub enum Lane {
    Control,
    Tokens,
    Bulk,
}
#[derive(Default)]
struct Usage {
    peers: HashMap<(PeerId, Lane), usize>,
    lanes: HashMap<Lane, Snapshot>,
}
/// One coherent lane snapshot. Cumulative values saturate at u64::MAX.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub struct Snapshot {
    pub active: usize,
    pub reserved_bytes: usize,
    pub accepted: u64,
    pub invalid: u64,
    pub peer_limited: u64,
    pub stream_limited: u64,
    pub byte_limited: u64,
    pub lock_wait_ns: u64,
    pub max_lock_wait_ns: u64,
}
#[derive(Clone, Default)]
pub struct Admission(Arc<Mutex<Usage>>);
#[must_use]
pub struct Permit {
    owner: Admission,
    peer: PeerId,
    lane: Lane,
    bytes: usize,
}
impl Admission {
    pub fn snapshot(&self, lane: Lane) -> io::Result<Snapshot> {
        let state = self
            .0
            .lock()
            .map_err(|_| io::Error::other("admission unavailable"))?;
        Ok(state.lanes.get(&lane).copied().unwrap_or_default())
    }
    /// Prometheus text format with fixed labels. The host owns endpoint access.
    pub fn prometheus(&self) -> io::Result<String> {
        use std::fmt::Write;
        let mut out = String::new();
        for (lane, label) in [
            (Lane::Control, "control"),
            (Lane::Tokens, "tokens"),
            (Lane::Bulk, "bulk"),
        ] {
            let snapshot = self.snapshot(lane)?;
            for (name, value) in [
                ("active", snapshot.active as u64),
                ("reserved_bytes", snapshot.reserved_bytes as u64),
                ("accepted_total", snapshot.accepted),
                ("invalid_total", snapshot.invalid),
                ("peer_limited_total", snapshot.peer_limited),
                ("stream_limited_total", snapshot.stream_limited),
                ("byte_limited_total", snapshot.byte_limited),
                ("lock_wait_nanoseconds_total", snapshot.lock_wait_ns),
                ("max_lock_wait_nanoseconds", snapshot.max_lock_wait_ns),
            ] {
                writeln!(out, r#"anp_admission_{name}{{lane="{label}"}} {value}"#)
                    .expect("String write");
            }
        }
        Ok(out)
    }

    pub fn reserve(&self, peer: PeerId, lane: Lane, maximum_bytes: usize) -> io::Result<Permit> {
        let (streams, limit) = match lane {
            Lane::Control => (4, 1024 * 1024),
            Lane::Tokens => (8, 4 * 1024 * 1024),
            Lane::Bulk => (2, 16 * 1024 * 1024),
        };
        let start = Instant::now();
        let mut state = self
            .0
            .lock()
            .map_err(|_| io::Error::other("admission unavailable"))?;
        let wait = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let peer_count = state.peers.get(&(peer, lane)).copied().unwrap_or(0);
        let stats = state.lanes.entry(lane).or_default();
        stats.lock_wait_ns = stats.lock_wait_ns.saturating_add(wait);
        stats.max_lock_wait_ns = stats.max_lock_wait_ns.max(wait);
        if maximum_bytes == 0 || maximum_bytes > limit {
            stats.invalid = stats.invalid.saturating_add(1);
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // Bound bookkeeping even when every reservation is only one byte.
        let rejected = if peer_count >= streams {
            Some(&mut stats.peer_limited)
        } else if stats.active >= 128 * streams {
            Some(&mut stats.stream_limited)
        } else if stats.reserved_bytes > limit - maximum_bytes {
            Some(&mut stats.byte_limited)
        } else {
            None
        };
        if let Some(n) = rejected {
            *n = n.saturating_add(1);
            return Err(io::ErrorKind::WouldBlock.into());
        }
        stats.active += 1;
        stats.reserved_bytes += maximum_bytes;
        stats.accepted = stats.accepted.saturating_add(1);
        *state.peers.entry((peer, lane)).or_default() += 1;
        Ok(Permit {
            owner: self.clone(),
            peer,
            lane,
            bytes: maximum_bytes,
        })
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.owner.0.lock() {
            let key = (self.peer, self.lane);
            if let Some(n) = state.peers.get_mut(&key) {
                *n -= 1;
                if *n == 0 {
                    state.peers.remove(&key);
                }
            }
            if let Some(stats) = state.lanes.get_mut(&self.lane) {
                stats.active -= 1;
                stats.reserved_bytes -= self.bytes;
            }
        }
    }
}
#[tokio::test]
async fn saturation_and_cancellation() {
    use Lane::*;
    let p = Admission::default();
    let a = PeerId::random();
    let b = PeerId::random();
    let unit = 8 * 1024 * 1024;
    let first = p.reserve(a, Bulk, unit).unwrap();
    let second = p.reserve(b, Bulk, unit).unwrap();
    for _ in 0..10000 {
        assert!(p.reserve(a, Bulk, 1).is_err());
    }
    let _control = p.reserve(a, Control, 1024).unwrap();
    let _tokens = p.reserve(a, Tokens, 1024).unwrap();
    let waiter = tokio::spawn(async move {
        let _permit = first;
        std::future::pending::<()>().await
    });
    waiter.abort();
    let _ = waiter.await;
    let _replacement = p.reserve(b, Bulk, 1).unwrap();
    assert!(p.reserve(b, Bulk, 1).is_err());
    drop(second);
    let _again = p.reserve(b, Bulk, unit).unwrap();
}

#[test]
fn bounded_metrics_distinguish_rejection_causes() {
    let p = Admission::default();
    let a = PeerId::random();
    let lane = Lane::Bulk;
    assert!(p.reserve(a, lane, 0).is_err());
    let big = p.reserve(a, lane, 16 * 1024 * 1024).unwrap();
    assert!(p.reserve(a, lane, 1).is_err());
    drop(big);
    let permits: Vec<_> = (0..256)
        .map(|_| p.reserve(PeerId::random(), lane, 1).unwrap())
        .collect();
    assert!(p.reserve(a, lane, 1).is_err());
    assert_eq!(p.snapshot(lane).unwrap().active, 256);
    drop(permits);
    let _first = p.reserve(a, lane, 1).unwrap();
    let _second = p.reserve(a, lane, 2).unwrap();
    assert!(p.reserve(a, lane, 1).is_err());
    let snap = p.clone().snapshot(lane).unwrap();
    assert_eq!(
        (
            snap.invalid,
            snap.byte_limited,
            snap.stream_limited,
            snap.peer_limited
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(
        (snap.active, snap.reserved_bytes, snap.accepted),
        (2, 3, 259)
    );
    assert!(snap.max_lock_wait_ns <= snap.lock_wait_ns);
    assert_eq!(p.snapshot(Lane::Tokens).unwrap(), Snapshot::default());
}

#[test]
fn export_has_fixed_cardinality() {
    let p = Admission::default();
    let id = PeerId::random();
    let permit = p.reserve(id, Lane::Tokens, 32).unwrap();
    let output = p.prometheus().unwrap();
    assert_eq!(output.lines().count(), 27);
    assert!(!output.contains(&id.to_string()));
    assert!(output.contains("anp_admission_reserved_bytes{lane=\"tokens\"} 32\n"));
    drop(permit);
    assert!(p
        .prometheus()
        .unwrap()
        .contains("anp_admission_active{lane=\"tokens\"} 0\n"));
}
