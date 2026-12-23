#![cfg(feature = "compact")]
use ai_native_protocol::binary::{compact::Policy, Registry};
use serde_json::{json, Value};
fn live(n: usize) -> String {
    let events: Vec<_> = (1..=n)
        .map(|i| json!({"seq":i,"step":0,"ms":i,"kind":if i==1{"started"}else{"tool"}}))
        .collect();
    json!({"protocol":"ai-native/live/0.1","run":"abc","agents":["x"],"events":events}).to_string()
}
#[test]
fn formats_and_bounds() {
    let r = Registry::standard().unwrap();
    let hello = r.propose(2, Policy::AUTO).unwrap();
    assert!(r.negotiate(2, true, &hello).is_err());
    assert!(r.compact(1, Policy::AUTO, &hello).is_err());
    assert!(r
        .compact(2, Policy::AUTO, &r.advertise(2, false).unwrap())
        .is_err());
    let auto = r.compact(2, Policy::AUTO, &hello).unwrap();
    let plain = r.compact(2, Policy::default(), &hello).unwrap();
    let packed = r.compact(2, Policy::PACKED, &hello).unwrap();
    for (n, flag) in [(2, 0), (45, 64), (200, 128)] {
        let data = live(n);
        let mut wire = Vec::new();
        auto.encode(42, &data).unwrap().append_to(&mut wire);
        assert_eq!(wire[3], 2 | 32 | flag);
        let decoded = auto.decode(42, &wire).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&decoded).unwrap(),
            serde_json::from_str::<Value>(&data).unwrap()
        );
        assert!(plain.decode(42, &wire).is_err());
        if flag != 0 {
            assert!(packed.decode(42, &wire).is_err())
        }
        assert!(auto.decode(1, &wire).is_err());
        for index in [2, 3, 8, 12, 15] {
            let mut copy = wire.clone();
            copy[index] ^= 1;
            assert!(auto.decode(42, &copy).is_err())
        }
        wire[3] |= 192;
        assert!(auto.decode(42, &wire).is_err());
    }
    assert!(auto.encode(1, "{}").is_err());
    let legacy = r.propose(2, Policy::default()).unwrap();
    let raw = r.compact(2, Policy::AUTO, &legacy).unwrap();
    let mut wire = Vec::new();
    raw.encode(42, &live(50)).unwrap().append_to(&mut wire);
    assert_eq!(wire[3], 2);
    assert_eq!(plain.decode(42, &wire).unwrap(), live(50));
}
#[test]
fn canonical_and_full_payload() {
    let r = Registry::standard().unwrap();
    let hello = r.propose(2, Policy::PACKED).unwrap();
    let c = r.compact(2, Policy::AUTO, &hello).unwrap();
    let mut wire = Vec::new();
    c.encode(4, &live(2)).unwrap().append_to(&mut wire);
    wire.push(0);
    let len = (wire.len() as u32 - 16).to_be_bytes();
    wire[8..12].copy_from_slice(&len);
    wire[12..16].copy_from_slice(&len);
    assert!(c.decode(4, &wire).is_err());
}

#[test]
fn independently_negotiated_compressors_and_limits() {
    let reg = Registry::standard().unwrap();
    for (policy, flag) in [
        (
            Policy {
                msgpack: false,
                lz4: true,
                zstd: false,
            },
            64,
        ),
        (
            Policy {
                msgpack: false,
                lz4: false,
                zstd: true,
            },
            128,
        ),
    ] {
        let hello = reg.propose(2, policy).unwrap();
        let c = reg.compact(2, Policy::AUTO, &hello).unwrap();
        let record = live(180);
        let mut bytes = Vec::new();
        c.encode(1, &record).unwrap().append_to(&mut bytes);
        assert_eq!(bytes[3], 2 | flag);
        assert_eq!(c.decode(1, &bytes).unwrap(), record);
        let mut small: Value = serde_json::from_str(&hello).unwrap();
        small["profile"]["max_bytes"] = json!(64);
        let limited = reg.compact(2, Policy::AUTO, &small.to_string()).unwrap();
        assert!(limited.decode(1, &bytes).is_err());
        assert!(limited.encode(1, &record).is_err());
        let deny = reg.compact(2, Policy::default(), &hello).unwrap();
        assert!(deny.decode(1, &bytes).is_err());
        bytes.truncate(bytes.len() - 5);
        let n = (bytes.len() as u32 - 16).to_be_bytes();
        bytes[8..12].copy_from_slice(&n);
        assert!(c.decode(1, &bytes).is_err());
    }
}
