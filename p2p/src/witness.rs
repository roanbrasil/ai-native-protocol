//! Experimental local checkpoint assessment. No blockchain or remote signer.
use crate::PeerId;
use ai_native_evidence::{Checkpoint, Id};
use libp2p::identity::{Keypair, PublicKey};

#[derive(Clone, Debug)]
pub struct Statement {
    pub thread: String,
    pub epoch: u64,
    pub previous: Option<Id>,
    pub snapshot: Checkpoint,
}
impl Statement {
    fn encode(&self) -> Option<Vec<u8>> {
        if self.thread.trim().is_empty()
            || self.thread.len() > 255
            || self.epoch == 0
            || self.snapshot.count == 0
            || self.snapshot.count > 4096
            || self.previous.is_some() != (self.epoch > 1)
        {
            return None;
        }
        let mut data = b"ai-native/0.1/witness/1\0".to_vec();
        data.push(self.thread.len() as u8);
        data.extend(self.thread.as_bytes());
        data.extend(self.epoch.to_be_bytes());
        if let Some(p) = self.previous {
            data.extend(p);
        }
        data.extend(self.snapshot.root);
        data.extend((self.snapshot.count as u64).to_be_bytes());
        Some(data)
    }
    pub fn attest(&self, key: &Keypair) -> Option<Attestation> {
        Some(Attestation {
            key: key.public(),
            signature: key.sign(&self.encode()?).ok()?,
        })
    }
}
pub struct Attestation {
    pub key: PublicKey,
    pub signature: Vec<u8>,
}

/// Require both pinned witnesses and the immediately preceding trusted statement.
pub fn accepts(
    thread: &str,
    last: Option<&Statement>,
    next: &Statement,
    pins: [PeerId; 2],
    votes: [&Attestation; 2],
) -> bool {
    if next.thread != thread || pins[0] == pins[1] {
        return false;
    }
    match last {
        Some(s)
            if s.thread == thread
                && s.epoch.checked_add(1) == Some(next.epoch)
                && next.previous == Some(s.snapshot.root)
                && next.snapshot.count >= s.snapshot.count => {}
        None if next.epoch == 1 => {}
        _ => return false,
    }
    let Some(data) = next.encode() else {
        return false;
    };
    pins.iter().all(|p| {
        votes
            .iter()
            .any(|v| v.key.to_peer_id() == *p && v.key.verify(&data, &v.signature))
    })
}

#[test]
fn synthetic_fork_and_staleness() {
    let a = Keypair::generate_ed25519();
    let b = Keypair::generate_ed25519();
    let pins = [a.public().to_peer_id(), b.public().to_peer_id()];
    let first = Statement {
        thread: "review".into(),
        epoch: 1,
        previous: None,
        snapshot: Checkpoint {
            root: [1; 32],
            count: 1,
        },
    };
    let x = first.attest(&a).unwrap();
    let y = first.attest(&b).unwrap();
    assert!(accepts("review", None, &first, pins, [&x, &y]));
    assert!(!accepts("review", None, &first, pins, [&x, &x]));
    assert!(!accepts("review", Some(&first), &first, pins, [&x, &y]));
    let mut next = Statement {
        thread: "review".into(),
        epoch: 2,
        previous: Some(first.snapshot.root),
        snapshot: Checkpoint {
            root: [2; 32],
            count: 2,
        },
    };
    let x = next.attest(&a).unwrap();
    let y = next.attest(&b).unwrap();
    assert!(accepts("review", Some(&first), &next, pins, [&y, &x]));
    next.snapshot.root = [3; 32];
    let fork = next.attest(&b).unwrap();
    assert!(!accepts("review", Some(&first), &next, pins, [&x, &fork]));
}
