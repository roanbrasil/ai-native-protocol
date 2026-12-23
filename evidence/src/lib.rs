//! Local, bounded, per-thread evidence snapshots for the AAP 0.1 profile.
use ai_native_protocol::{aap_adapter, Result};
use cid::{multihash::Multihash, Cid};
use rs_merkle::{algorithms::Sha256, Hasher, MerkleProof, MerkleTree};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Id = [u8; 32];
const MAX_EVENTS: usize = 4096;
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub actor: String,
    pub clock: u64,
    pub parents: Vec<Id>,
    pub decision: String,
}
impl Event {
    pub fn block(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(self).map_err(|_| "encoding")
    }
    pub fn id(&self) -> Result<Id> {
        Ok(Sha256::hash(&self.block()?))
    }
    pub fn cid(&self) -> Result<Cid> {
        let hash = Multihash::<64>::wrap(0x12, &self.id()?).map_err(|_| "multihash")?;
        Ok(Cid::new_v1(0x55, hash))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub root: Id,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inclusion {
    pub index: usize,
    pub siblings: Vec<Id>,
}

fn leaf(id: Id) -> Id {
    Sha256::hash(
        &[
            b"ai-native/0.1/ayllu/aap/0.1/evidence/leaf/".as_slice(),
            &id,
        ]
        .concat(),
    )
}

impl Inclusion {
    /// The caller must supply an independently trusted checkpoint.
    pub fn verify(&self, event: &Event, trusted: Checkpoint) -> bool {
        if trusted.count > MAX_EVENTS || self.index >= trusted.count || self.siblings.len() > 12 {
            return false;
        }
        let Ok(id) = event.id() else { return false };
        MerkleProof::<Sha256>::new(self.siblings.clone()).verify(
            trusted.root,
            &[self.index],
            &[leaf(id)],
            trusted.count,
        )
    }
}

#[derive(Default, Clone)]
pub struct Journal {
    events: BTreeMap<Id, Event>,
    heads: BTreeSet<Id>,
    thread: Option<String>,
    bytes: usize,
}
impl Journal {
    pub fn heads(&self) -> impl Iterator<Item = &Id> {
        self.heads.iter()
    }
    pub fn event(&self, id: &Id) -> Option<&Event> {
        self.events.get(id)
    }
    pub fn append(&mut self, actor: &str, decision: &str) -> Result<Id> {
        let parents: Vec<_> = self.heads.iter().copied().collect();
        let clock = self.next_clock(&parents)?;
        self.insert(Event {
            actor: actor.into(),
            clock,
            parents,
            decision: decision.into(),
        })
    }
    fn next_clock(&self, parents: &[Id]) -> Result<u64> {
        let mut clock = 0;
        for id in parents {
            clock = clock.max(self.events.get(id).ok_or("unknown_parent")?.clock);
        }
        clock.checked_add(1).ok_or("clock_overflow")
    }
    fn insert(&mut self, event: Event) -> Result<Id> {
        let block = event.block()?;
        let id = Sha256::hash(&block);
        if self.events.contains_key(&id) {
            return Ok(id);
        }
        if self.events.len() >= MAX_EVENTS || self.bytes + block.len() + 2 > MAX_BYTES {
            return Err("journal_limit");
        }
        if event.actor.trim().is_empty()
            || event.actor.len() > 255
            || event.actor.chars().any(char::is_control)
        {
            return Err("invalid_actor");
        }
        if event.parents.windows(2).any(|p| p[0] >= p[1])
            || event.clock != self.next_clock(&event.parents)?
        {
            return Err("invalid_causality");
        }
        let adapter = aap_adapter();
        if event.decision.len() > adapter.max_bytes {
            return Err("payload_too_large");
        }
        let thread = (adapter.validate)(&event.decision)?;
        if self.thread.as_ref().is_some_and(|t| *t != thread) {
            return Err("different_thread");
        }
        self.thread = Some(thread);
        for parent in &event.parents {
            self.heads.remove(parent);
        }
        self.heads.insert(id);
        self.bytes += block.len() + 1;
        self.events.insert(id, event);
        Ok(id)
    }
    fn ordered(&self) -> Vec<&Event> {
        let mut events: Vec<_> = self.events.values().collect();
        events.sort_by_key(|e| e.clock);
        events
    }
    pub fn export(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(&self.ordered()).map_err(|_| "encoding")
    }
    /// Accept a complete snapshot in any order. Invalid imports leave the receiver unchanged.
    pub fn merge(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > MAX_BYTES {
            return Err("journal_limit");
        }
        let mut incoming: Vec<Event> =
            serde_json::from_slice(bytes).map_err(|_| "invalid_snapshot")?;
        if incoming.len() > MAX_EVENTS {
            return Err("journal_limit");
        }
        incoming.sort_by_key(|e| e.clock);
        let mut staged = self.clone();
        for event in incoming {
            staged.insert(event)?;
        }
        *self = staged;
        Ok(())
    }
    fn tree(&self) -> MerkleTree<Sha256> {
        MerkleTree::from_leaves(&self.events.keys().copied().map(leaf).collect::<Vec<_>>())
    }
    pub fn checkpoint(&self) -> Option<Checkpoint> {
        Some(Checkpoint {
            root: self.tree().root()?,
            count: self.events.len(),
        })
    }
    pub fn prove(&self, id: Id) -> Option<Inclusion> {
        let index = self.events.keys().position(|key| *key == id)?;
        Some(Inclusion {
            index,
            siblings: self.tree().proof(&[index]).proof_hashes().to_vec(),
        })
    }
}

impl Journal {
    /// Return events not implied by the receiver's known heads. An unknown
    /// head triggers a conservative full response. No partial transfer is applied.
    pub fn delta(&self, heads: &[Id], byte_budget: usize) -> Result<Vec<u8>> {
        if heads.len() > MAX_EVENTS {
            return Err("too_many_heads");
        }
        let mut pending = heads.to_vec();
        let mut covered = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !covered.insert(id) {
                continue;
            }
            let Some(event) = self.event(&id) else {
                covered.clear();
                break;
            };
            pending.extend_from_slice(&event.parents);
        }
        let mut missing: Vec<_> = self
            .events
            .iter()
            .filter(|(id, _)| !covered.contains(*id))
            .map(|(_, e)| e)
            .collect();
        missing.sort_by_key(|e| e.clock);
        let data = serde_json::to_vec(&missing).map_err(|_| "encoding")?;
        if data.len() > byte_budget {
            return Err("budget_exceeded");
        }
        Ok(data)
    }
}

pub mod packet;
