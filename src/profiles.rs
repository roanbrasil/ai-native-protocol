//! Explicit local dispatch. Remote data cannot install adapters.
use crate::{live, negotiation::Offer, Adapter, Profile, Result, BINDINGS, PARENT};
use serde_json::{json, Value};

pub const PROFILES: [&str; 3] = ["decision", "live", "offer"];
impl Profile {
    pub fn named(name: &str) -> Result<Self> {
        let adapter = match name {
            "decision" => return Self::aap(),
            "live" => Adapter {
                profile: "ai-native/live/0.1",
                operation: "run.snapshot",
                features: &["run.sequence"],
                max_bytes: 32768,
                validate: live::thread,
            },
            "offer" => Adapter {
                profile: "ai-native/offer/0.1",
                operation: "service.offer",
                features: &["offer.fixed-price"],
                max_bytes: 16384,
                validate: |payload| {
                    if !payload.trim_start().starts_with('{') {
                        return Err("invalid_offer");
                    }
                    let offer: Offer =
                        serde_json::from_str(payload).map_err(|_| "invalid_offer")?;
                    offer.validate()?;
                    Ok(offer.request_id)
                },
            },
            _ => return Err("unsupported_profile"),
        };
        let manifest = json!({"parent":PARENT,"profile":adapter.profile,"operation":adapter.operation,"requires":adapter.features,"bindings":BINDINGS,"max_bytes":adapter.max_bytes});
        Self::load(&manifest.to_string(), adapter)
    }
    pub fn catalog() -> Result<Value> {
        let mut value = json!({});
        for name in PROFILES {
            value[name] = Self::named(name)?.describe()
        }
        Ok(value)
    }
}
