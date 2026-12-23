//! Validate a complete prefix of a single sequential agent run.
use crate::{Result, LIMIT};
use serde::Deserialize;
use serde_json::{json, Value};

// Field order matches the sorted MessagePack map representation.
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Run {
    agents: Vec<String>,
    events: Vec<MapEvent>,
    protocol: String,
    run: String,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Event {
    kind: String,
    ms: u64,
    seq: usize,
    step: usize,
}

#[derive(serde::Serialize)]
#[serde(transparent)]
struct MapEvent(Event);
// Serde structs also accept positional arrays. Require objects in one pass.
impl<'de> Deserialize<'de> for MapEvent {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = MapEvent;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an event map")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> std::result::Result<MapEvent, A::Error> {
                Event::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(MapEvent)
            }
        }
        d.deserialize_map(Visitor)
    }
}
fn identifier(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}
pub fn inspect(input: &str) -> Result<Value> {
    let (r, step, state, ms) = validate(input)?;
    Ok(
        json!({"run":r.run,"agent":r.agents[step],"step":step,"state":state,"seq":r.events.len(),"ms":ms}),
    )
}
pub(crate) fn thread(input: &str) -> Result<String> {
    Ok(validate(input)?.0.run)
}
fn validate(input: &str) -> Result<(Run, usize, &'static str, u64)> {
    if input.len() > LIMIT {
        return Err("record_too_large");
    }
    if !input.trim_start().starts_with('{') {
        return Err("invalid_run");
    }
    let r: Run = serde_json::from_str(input).map_err(|_| "invalid_run")?;
    validate_run(r)
}
fn validate_run(r: Run) -> Result<(Run, usize, &'static str, u64)> {
    if r.protocol != "ai-native/live/0.1"
        || !identifier(&r.run)
        || !(1..=6).contains(&r.agents.len())
        || !r.agents.iter().all(|a| identifier(a))
        || !(1..=256).contains(&r.events.len())
    {
        return Err("invalid_run");
    }
    let (mut state, mut step, mut ms) = ("new", 0, 0);
    for (i, MapEvent(e)) in r.events.iter().enumerate() {
        if e.seq != i + 1 || e.ms < ms || e.ms > 9_007_199_254_740_991 {
            return Err("invalid_order");
        }
        ms = e.ms;
        state = match (state, e.kind.as_str()) {
            ("new", "started") => "running",
            ("running", "tool") => "running",
            ("running", "waiting") if step + 1 < r.agents.len() => "waiting",
            ("waiting", "started") => {
                step += 1;
                "running"
            }
            ("running", "completed") if step + 1 == r.agents.len() => "completed",
            ("running", "failed") => "failed",
            ("running" | "waiting", "cancelled") => "cancelled",
            _ => return Err("invalid_transition"),
        };
        if e.step != step {
            return Err("invalid_step");
        }
    }
    Ok((r, step, state, ms))
}

#[cfg(feature = "compact")]
pub(crate) fn pack(input: &str) -> Result<Vec<u8>> {
    let (r, ..) = validate(input)?;
    rmp_serde::to_vec_named(&r).map_err(|_| "invalid_messagepack")
}
#[cfg(feature = "compact")]
pub(crate) fn unpack(bytes: &[u8]) -> Result<String> {
    let mut decoder = rmp_serde::Deserializer::from_read_ref(bytes);
    decoder.set_max_depth(32);
    let r = Run::deserialize(&mut decoder).map_err(|_| "invalid_messagepack")?;
    let (r, ..) = validate_run(r)?;
    if rmp_serde::to_vec_named(&r).map_err(|_| "invalid_messagepack")? != bytes {
        return Err("noncanonical_messagepack");
    }
    serde_json::to_string(&r).map_err(|_| "invalid_run")
}
#[test]
fn event_arrays_rejected() {
    assert!(inspect(
        r#"{"protocol":"ai-native/live/0.1","run":"a","agents":["a"],"events":[["started",0,1,0]]}"#
    )
    .is_err())
}
#[test]
fn handoffs() {
    let valid = include_str!("../examples/live.json");
    assert_eq!(inspect(valid).unwrap()["state"], "completed");
    for (before, after) in [
        ("23", "123"),
        ("waiting", "tool"),
        ("completed", "started"),
        ("\"seq\":2", "\"seq\":1"),
        ("\"step\":1", "\"step\":0"),
        ("\"ms\":0", "\"prompt\":\"private\",\"ms\":0"),
    ] {
        assert!(inspect(&valid.replace(before, after)).is_err());
    }
    let mut r: Value = serde_json::from_str(valid).unwrap();
    r["events"].as_array_mut().unwrap().truncate(3);
    assert_eq!(inspect(&r.to_string()).unwrap()["state"], "waiting");
    r["events"][2]["kind"] = json!("cancelled");
    assert_eq!(inspect(&r.to_string()).unwrap()["state"], "cancelled");
}
