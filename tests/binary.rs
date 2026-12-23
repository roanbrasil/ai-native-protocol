use ai_native_protocol::{binary::Registry, Adapter, Profile};
use std::borrow::Cow;
const LIVE: &str = include_str!("../examples/live.json");
#[test]
fn strict_negotiation_and_borrowed_fast_path() {
    let reg = Registry::standard().unwrap();
    let offer = reg.advertise(2, true).unwrap();
    assert!(reg.negotiate(1, true, &offer).is_err());
    for (field, value) in [
        ("version", "2"),
        ("code", "4"),
        ("requires", "[]"),
        ("max_bytes", "0"),
        ("operation", "\"execute\""),
    ] {
        let mut h: serde_json::Value = serde_json::from_str(&offer).unwrap();
        h[field] = serde_json::from_str(value).unwrap();
        assert!(reg.negotiate(2, true, &h.to_string()).is_err());
    }
    for local in [true, false] {
        for remote in [true, false] {
            let c = reg
                .negotiate(2, local, &reg.advertise(2, remote).unwrap())
                .unwrap();
            assert_eq!(c.compression(), local && remote);
            let f = c.encode(5, LIVE).unwrap();
            assert_eq!(matches!(f.body, Cow::Owned(_)), local && remote);
            let mut bytes = Vec::new();
            f.append_to(&mut bytes);
            let data = c.decode(5, &bytes).unwrap();
            assert_eq!(data, LIVE);
            assert_eq!(matches!(data, Cow::Owned(_)), local && remote);
            assert!(c.decode(4, &bytes).is_err());
            assert!(c.encode(0, LIVE).is_err());
            assert!(c.encode(5, "{}").is_err());
            for i in 0..bytes.len() {
                assert!(c.decode(5, &bytes[..i]).is_err());
            }
            for i in [0, 1, 2, 3, 4, 8, 12, 15] {
                let mut wrong = bytes.clone();
                wrong[i] ^= 1;
                assert!(c.decode(5, &wrong).is_err());
            }
            if local && remote {
                assert!(reg
                    .negotiate(2, false, &offer)
                    .unwrap()
                    .decode(5, &bytes)
                    .is_err());
                bytes.push(0);
                let n = bytes.len() as u32 - 16;
                bytes[8..12].copy_from_slice(&n.to_be_bytes());
                assert!(c.decode(5, &bytes).is_err());
            }
        }
    }
}
#[test]
fn private_registry() {
    let mut reg = Registry::standard().unwrap();
    let custom = || {
        Profile::load(r#"{"parent":"ai-native/0.1","profile":"local/1","operation":"read","requires":[],"max_bytes":80,"bindings":["a2a@1.0"]}"#,Adapter{profile:"local/1",operation:"read",features:&[],max_bytes:80,validate:|s|if s=="{}"{Ok("sample".into())}else{Err("invalid")}}).unwrap()
    };
    assert!(reg.register(1, custom()).is_err());
    reg.register(65, custom()).unwrap();
    assert!(reg.register(65, custom()).is_err());
    assert!(reg.register(66, custom()).is_err());
    let hello = reg.advertise(65, true).unwrap();
    let codec = reg.negotiate(65, true, &hello).unwrap();
    assert!(codec.encode(1, "{}").is_ok());
    assert!(codec.encode(1, "[]").is_err());
    assert!(Registry::standard()
        .unwrap()
        .negotiate(65, true, &hello)
        .is_err());
}
