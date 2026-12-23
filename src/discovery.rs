//! Capability exchange for a single operation. The host supplies peer documents.
use crate::{Profile, Result, LIMIT, PARENT};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Peer {
    parent: String,
    profile: String,
    operation: String,
    supports: Vec<String>,
    bindings: Vec<String>,
    max_bytes: usize,
}

impl Profile {
    pub fn describe(&self) -> Value {
        json!({
            "parent":PARENT,
            "profile":self.manifest.profile,
            "operation":self.manifest.operation,
            "supports":self.required(),
            "bindings":self.manifest.bindings,
            "max_bytes":self.manifest.max_bytes
        })
    }

    fn peer(&self, document: &str) -> Result<(String, usize)> {
        if document.len() > LIMIT {
            return Err("record_too_large");
        }
        let peer: Peer = serde_json::from_str(document).map_err(|_| "invalid_peer")?;
        if peer.parent != PARENT {
            return Err("unsupported_parent");
        }
        if peer.profile != self.manifest.profile || peer.operation != self.manifest.operation {
            return Err("unsupported_profile");
        }
        if peer.max_bytes == 0 {
            return Err("invalid_peer");
        }
        let bindings: Vec<_> = peer.bindings.iter().map(String::as_str).collect();
        let features: Vec<_> = peer.supports.iter().map(String::as_str).collect();
        let binding = self.negotiate(&bindings, &features)?;
        Ok((
            binding.to_owned(),
            peer.max_bytes.min(self.manifest.max_bytes),
        ))
    }

    pub fn select_peer(&self, document: &str) -> Result<Value> {
        let (binding, limit) = self.peer(document)?;
        Ok(json!({"binding":binding,"max_bytes":limit,"requires":self.required()}))
    }

    pub fn pack_for(&self, document: &str, payload: &str) -> Result<String> {
        self.session(document)?.pack(payload)
    }
    /// Negotiate once per authenticated peer and capability revision.
    pub fn session(&self, document: &str) -> Result<Session<'_>> {
        let (binding, limit) = self.peer(document)?;
        Ok(Session {
            profile: self,
            binding,
            limit,
        })
    }
}

/// Discard on reconnect, peer changes or policy/capability updates.
pub struct Session<'a> {
    profile: &'a Profile,
    binding: String,
    limit: usize,
}
impl Session<'_> {
    pub fn binding(&self) -> &str {
        &self.binding
    }
    pub fn max_bytes(&self) -> usize {
        self.limit
    }
    pub fn pack(&self, payload: &str) -> Result<String> {
        self.profile.encode(&self.binding, payload, self.limit)
    }
    pub fn unpack<'a>(&self, wire: &'a str) -> Result<&'a str> {
        let payload = self.profile.decode(&self.binding, wire)?;
        if payload.len() > self.limit {
            return Err("payload_too_large");
        }
        Ok(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = include_str!("../examples/split.json");
    #[test]
    fn respects_peer_order_and_limit() {
        let p = Profile::aap().unwrap();
        let mut peer = p.describe();
        peer["bindings"] = json!(["future", "a2a@1.0", "kafka-value@1"]);
        let wire = p.pack_for(&peer.to_string(), SAMPLE).unwrap();
        assert!(p.unpack("a2a@1.0", &wire).is_ok());
        peer["max_bytes"] = json!(64);
        assert_eq!(
            p.pack_for(&peer.to_string(), SAMPLE),
            Err("payload_too_large")
        );
    }
    #[test]
    fn rejects_incompatible_peers() {
        let p = Profile::aap().unwrap();
        for (field, value, err) in [
            ("parent", json!("other"), "unsupported_parent"),
            ("operation", json!("execute"), "unsupported_profile"),
            ("bindings", json!(["unknown"]), "no_common_binding"),
            (
                "supports",
                json!(["thread", "aap.tally"]),
                "missing_capability",
            ),
        ] {
            let mut peer = p.describe();
            peer[field] = value;
            assert_eq!(p.pack_for(&peer.to_string(), SAMPLE), Err(err));
        }
    }
}
