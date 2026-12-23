//! Validate a complete prefix of a single sequential agent run.
use crate::{Result, LIMIT};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    protocol: String,
    run: String,
    agents: Vec<String>,
    events: Vec<Event>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    seq: usize,
    step: usize,
    ms: u64,
    kind: String,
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
    let raw: Value = serde_json::from_str(input).map_err(|_| "invalid_run")?;
    if !raw["events"]
        .as_array()
        .is_some_and(|events| events.iter().all(Value::is_object))
    {
        return Err("invalid_run");
    }
    let r: Run = serde_json::from_str(input).map_err(|_| "invalid_run")?;
    if r.protocol != "ai-native/live/0.1"
        || !identifier(&r.run)
        || !(1..=6).contains(&r.agents.len())
        || !r.agents.iter().all(|a| identifier(a))
        || !(1..=256).contains(&r.events.len())
    {
        return Err("invalid_run");
    }
    let (mut state, mut step, mut ms) = ("new", 0, 0);
    for (i, e) in r.events.iter().enumerate() {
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
