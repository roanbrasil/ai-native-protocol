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
