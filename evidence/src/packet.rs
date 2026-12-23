//! Host-side model. One record per ordered endpoint pair, channel and sequence.
use crate::{Id, Result};
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub sender: String,
    pub receiver: String,
    pub channel: String,
    pub sequence: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Unknown,
    Acknowledged(Id),
}

#[derive(Debug, Default)]
pub struct Receipts(std::collections::BTreeMap<Key, (Id, Status)>);
impl Receipts {
    /// True only on first acceptance of a validated packet. Persist before dispatch.
    pub fn accept(&mut self, key: Key, body: Id) -> Result<bool> {
        if key.sequence == 0
            || [&key.sender, &key.receiver, &key.channel]
                .iter()
                .any(|v| v.trim().is_empty() || v.len() > 128)
        {
            return Err("invalid_key");
        }
        if let Some((prior, _)) = self.0.get(&key) {
            return if prior == &body {
                Ok(false)
            } else {
                Err("sequence_conflict")
            };
        }
        if self.0.len() >= super::MAX_EVENTS {
            return Err("full");
        }
        self.0.insert(key, (body, Status::Pending));
        Ok(true)
    }
    pub fn status(&self, key: &Key) -> Option<Status> {
        self.0.get(key).map(|(_, s)| *s)
    }
    pub fn timeout(&mut self, key: &Key) -> Result<()> {
        let (_, s) = self.0.get_mut(key).ok_or("missing")?;
        if *s == Status::Pending {
            *s = Status::Unknown
        }
        Ok(())
    }
    /// Call only after authenticating the response and its endpoint binding.
    pub fn ack(&mut self, key: &Key, body: Id, receipt: Id) -> Result<()> {
        let (expected, s) = self.0.get_mut(key).ok_or("missing")?;
        if expected != &body || matches!(*s,Status::Acknowledged(old) if old!=receipt) {
            return Err("conflict");
        }
        *s = Status::Acknowledged(receipt);
        Ok(())
    }
}
#[test]
fn late_ack_and_retries() {
    let mut r = Receipts::default();
    let mut k = Key {
        sender: "a".into(),
        receiver: "b".into(),
        channel: "tasks".into(),
        sequence: 0,
    };
    let b = [1; 32];
    let a = [2; 32];
    assert!(r.accept(k.clone(), b).is_err());
    k.sequence = 1;
    assert!(r.ack(&k, b, a).is_err());
    assert_eq!(r.accept(k.clone(), b), Ok(true));
    r.timeout(&k).unwrap();
    assert_eq!(r.status(&k), Some(Status::Unknown));
    assert_eq!(r.accept(k.clone(), b), Ok(false));
    assert!(r.accept(k.clone(), a).is_err());
    assert!(r.ack(&k, a, b).is_err());
    r.ack(&k, b, a).unwrap();
    r.ack(&k, b, a).unwrap();
    assert!(r.ack(&k, b, b).is_err());
    r.timeout(&k).unwrap();
    assert_eq!(r.status(&k), Some(Status::Acknowledged(a)));
    k.channel = "other".into();
    assert_eq!(r.accept(k, b), Ok(true));
}

#[test]
fn disconnect_before_and_after_acceptance() {
    let key = Key {
        sender: "producer".into(),
        receiver: "worker".into(),
        channel: "epoch1".into(),
        sequence: 1,
    };
    let mut inbox = Receipts::default();
    let body = [3; 32];
    // First connection breaks before validation. No dispatch.
    assert_eq!(inbox.status(&key), None);
    let mut executions = 0;
    for _ in 0..3 {
        if inbox.accept(key.clone(), body).unwrap() {
            executions += 1;
        }
        // Connection breaks after acceptance but before receipt delivery.
        inbox.timeout(&key).unwrap();
    }
    assert_eq!(executions, 1);
    inbox.ack(&key, body, [4; 32]).unwrap();
    assert_eq!(inbox.accept(key, body), Ok(false));
}
