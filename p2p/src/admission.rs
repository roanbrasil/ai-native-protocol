//! Fail-fast per-class reservations. Hold the returned permit until all buffers drop.
use crate::PeerId;
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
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
    bytes: HashMap<Lane, usize>,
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
    pub fn reserve(&self, peer: PeerId, lane: Lane, maximum_bytes: usize) -> io::Result<Permit> {
        let (streams, limit) = match lane {
            Lane::Control => (4, 1024 * 1024),
            Lane::Tokens => (8, 4 * 1024 * 1024),
            Lane::Bulk => (2, 16 * 1024 * 1024),
        };
        if maximum_bytes == 0 || maximum_bytes > limit {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut state = self
            .0
            .lock()
            .map_err(|_| io::Error::other("admission unavailable"))?;
        if state.peers.get(&(peer, lane)).copied().unwrap_or(0) >= streams
            || state.bytes.get(&lane).copied().unwrap_or(0) > limit - maximum_bytes
        {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        *state.peers.entry((peer, lane)).or_default() += 1;
        *state.bytes.entry(lane).or_default() += maximum_bytes;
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
            if let Some(n) = state.bytes.get_mut(&self.lane) {
                *n -= self.bytes;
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
