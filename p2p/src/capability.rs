//! Exact capability discovery keys. Verify the returned profile before use.
use libp2p::kad::RecordKey;

/// Build a versioned provider lookup key without ambiguous separators.
pub fn capability_key(profile: &str, operation: &str) -> Option<RecordKey> {
    let mut key = b"/ai-native/capability/0.1/".to_vec();
    for value in [profile, operation] {
        if value.trim().is_empty() || value.len() > 255 || value.chars().any(char::is_control) {
            return None;
        }
        key.push(value.len() as u8);
        key.extend_from_slice(value.as_bytes());
    }
    Some(RecordKey::new(&key))
}

#[test]
fn distinct_capabilities() {
    assert_ne!(capability_key("a/b", "c"), capability_key("a", "b/c"));
    assert!(capability_key("ayllu/aap/0.1", "debate.decision").is_some());
    assert!(capability_key("", "x").is_none());
    assert!(capability_key("a", &"x".repeat(256)).is_none());
}

use crate::{read_frame, Control, PeerId, CAPABILITIES};
use std::{collections::HashMap, io, time::Duration};

/// Query an authenticated candidate. The caller must still validate the returned offer.
pub async fn live_offer(
    control: &mut Control,
    peer: PeerId,
    deadline: Duration,
) -> io::Result<String> {
    tokio::time::timeout(deadline, async {
        let mut stream = control
            .open_stream(peer, CAPABILITIES)
            .await
            .map_err(io::Error::other)?;
        String::from_utf8(read_frame(&mut stream).await?)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    })
    .await
    .map_err(|_| io::ErrorKind::TimedOut)?
}

pub const TOPIC: &str = "/ai-native/notices/0.1";
pub fn notice(key: &RecordKey, expires: u64) -> Vec<u8> {
    let mut buf = expires.to_be_bytes().to_vec();
    buf.extend(key.as_ref());
    buf
}

#[derive(Default)]
pub struct Notices(HashMap<(PeerId, Vec<u8>), u64>);
impl Notices {
    /// Consume only signed messages from strict GossipSub. Filter authorized sources separately.
    pub fn observe(
        &mut self,
        msg: &libp2p::gossipsub::Message,
        expected: &RecordKey,
        now: u64,
    ) -> Option<PeerId> {
        let source = msg.source?;
        if msg.topic != libp2p::gossipsub::IdentTopic::new(TOPIC).hash()
            || msg.data.get(8..) != Some(expected.as_ref())
        {
            return None;
        }
        let expires = u64::from_be_bytes(msg.data[..8].try_into().ok()?);
        if expires <= now || expires - now > 60 {
            return None;
        }
        self.0.retain(|_, end| *end > now);
        let k = (source, expected.to_vec());
        if self.0.get(&k).is_some_and(|end| *end >= expires)
            || (!self.0.contains_key(&k) && self.0.len() >= 1024)
        {
            return None;
        }
        self.0.insert(k, expires);
        Some(source)
    }
}

use ai_native_protocol::Profile;
use std::{collections::HashSet, time::Instant};

/// A capability is usable only after an authorized peer answers a live probe.
pub struct ProviderRegistry {
    key: RecordKey,
    profile: Profile,
    allowed: HashSet<PeerId>,
    notices: Notices,
    verified: HashMap<PeerId, (Instant, String)>,
}

impl ProviderRegistry {
    pub fn new(profile: Profile, allowed: HashSet<PeerId>) -> io::Result<Self> {
        let doc = profile.describe();
        let key = capability_key(
            doc["profile"].as_str().unwrap_or_default(),
            doc["operation"].as_str().unwrap_or_default(),
        )
        .ok_or(io::ErrorKind::InvalidInput)?;
        if allowed.len() > 1024 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self {
            key,
            profile,
            allowed,
            notices: Notices::default(),
            verified: HashMap::new(),
        })
    }

    pub fn key(&self) -> &RecordKey {
        &self.key
    }

    /// Filter results of the active get_providers query for this profile.
    pub fn candidates(&self, key: &RecordKey, peers: &HashSet<PeerId>) -> Vec<PeerId> {
        if key != &self.key {
            return Vec::new();
        }
        let mut result: Vec<_> = self.allowed.intersection(peers).copied().collect();
        result.sort_unstable();
        result
    }

    /// Only pass messages from the strict signed GossipSub behaviour.
    pub fn observe(&mut self, msg: &libp2p::gossipsub::Message, now: u64) -> Option<PeerId> {
        if !self.allowed.contains(&msg.source?) {
            return None;
        }
        let peer = self.notices.observe(msg, &self.key, now)?;
        self.verified.remove(&peer);
        Some(peer)
    }

    /// Poll the swarm concurrently. Cancellation or failure drops the old lease.
    pub async fn refresh(
        &mut self,
        control: &mut Control,
        peer: PeerId,
        timeout: Duration,
    ) -> io::Result<()> {
        self.verified.remove(&peer);
        if !self.allowed.contains(&peer) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let doc = live_offer(control, peer, timeout).await?;
        self.profile
            .session(&doc)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        self.verified.insert(peer, (Instant::now(), doc));
        Ok(())
    }

    pub fn session(&self, peer: &PeerId) -> Option<ai_native_protocol::Session<'_>> {
        let (since, doc) = self.verified.get(peer)?;
        if since.elapsed() >= Duration::from_secs(30) {
            return None;
        }
        self.profile.session(doc).ok()
    }

    pub fn disconnected(&mut self, peer: &PeerId) {
        self.verified.remove(peer);
    }

    pub fn revoke(&mut self, peer: &PeerId) {
        self.allowed.remove(peer);
        self.disconnected(peer);
    }
}

#[test]
fn registry_expires_and_filters_candidates() {
    let peer = PeerId::random();
    let other = PeerId::random();
    let mut registry = ProviderRegistry::new(Profile::aap().unwrap(), [peer].into()).unwrap();
    let peers = [peer, other].into();
    assert_eq!(registry.candidates(registry.key(), &peers), vec![peer]);
    assert!(registry
        .candidates(&capability_key("other", "op").unwrap(), &peers)
        .is_empty());
    let doc = registry.profile.describe().to_string();
    registry.verified.insert(
        peer,
        (Instant::now() - Duration::from_secs(31), doc.clone()),
    );
    assert!(registry.session(&peer).is_none());
    registry.verified.insert(peer, (Instant::now(), doc));
    assert!(registry.session(&peer).is_some());
    registry.disconnected(&peer);
    assert!(registry.session(&peer).is_none());
}
