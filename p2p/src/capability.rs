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
