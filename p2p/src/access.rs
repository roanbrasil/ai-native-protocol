//! Host-owned peer grants. Use authenticated stream metadata, never request fields.
use crate::{PeerId, StreamProtocol};
use libp2p::identity::Keypair;
use std::{
    collections::HashMap,
    io,
    sync::{Arc, RwLock, Weak},
};

/// The caller owns the secret store and must clear the input after use.
pub fn restore(bytes: &[u8]) -> io::Result<Keypair> {
    Keypair::from_protobuf_encoding(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid local identity"))
}

type Grants = HashMap<(PeerId, StreamProtocol), Arc<()>>;
#[derive(Default, Clone)]
pub struct Policy(Arc<RwLock<Grants>>);
pub struct Grant(Weak<()>);

impl Policy {
    /// Atomically replace a trusted configuration. Invalidate even previously issued grants.
    pub fn replace(
        &self,
        allowed: impl IntoIterator<Item = (PeerId, StreamProtocol)>,
    ) -> io::Result<()> {
        let fresh = allowed.into_iter().map(|k| (k, Arc::new(()))).collect();
        *self
            .0
            .write()
            .map_err(|_| io::Error::other("policy unavailable"))? = fresh;
        Ok(())
    }
    pub fn authorize(&self, peer: PeerId, protocol: StreamProtocol) -> io::Result<Grant> {
        self.0
            .read()
            .ok()
            .and_then(|map| map.get(&(peer, protocol)).map(|x| Grant(Arc::downgrade(x))))
            .ok_or(io::ErrorKind::PermissionDenied.into())
    }
}
impl Grant {
    pub fn check(&self) -> io::Result<()> {
        (self.0.strong_count() != 0)
            .then_some(())
            .ok_or(io::ErrorKind::PermissionDenied.into())
    }
}
#[test]
fn restore_and_revoke() {
    use crate::{CAPABILITIES, DECISIONS};
    let key = Keypair::generate_ed25519();
    let id = key.public().to_peer_id();
    assert_eq!(
        restore(&key.to_protobuf_encoding().unwrap())
            .unwrap()
            .public()
            .to_peer_id(),
        id
    );
    assert!(restore(&[]).is_err());
    let p = Policy::default();
    assert!(p.authorize(id, DECISIONS).is_err());
    p.replace([(id, DECISIONS)]).unwrap();
    assert!(p.authorize(id, CAPABILITIES).is_err());
    let g = p.authorize(id, DECISIONS).unwrap();
    g.check().unwrap();
    p.clone().replace([]).unwrap();
    assert!(g.check().is_err());
    p.replace([(id, DECISIONS)]).unwrap();
    assert!(g.check().is_err());
}
