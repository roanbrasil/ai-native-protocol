use ai_native_protocol::{Profile, PROFILES};
use serde_json::{json, Value};
const DATA: [&str; 3] = [
    include_str!("../examples/split.json"),
    include_str!("../examples/live.json"),
    include_str!("../examples/offer.json"),
];

#[test]
fn all_profiles_all_binding_pairs() {
    let catalog = Profile::catalog().unwrap();
    assert_eq!(catalog["decision"], Profile::aap().unwrap().describe());
    for (name, payload) in PROFILES.into_iter().zip(DATA) {
        let profile = Profile::named(name).unwrap();
        let bindings = catalog[name]["bindings"].as_array().unwrap();
        assert_eq!(bindings.len(), 4);
        for source in bindings {
            let src = source.as_str().unwrap();
            let wire = profile.pack(&[src], payload).unwrap();
            for target in bindings {
                let mut peer = profile.describe();
                peer["bindings"] = json!(["unknown", target]);
                let doc = peer.to_string();
                let session = profile.session(&doc).unwrap();
                assert_eq!(session.binding(), target.as_str().unwrap());
                let unpacked = profile.unpack(src, &wire).unwrap();
                let bridged = session.pack(&unpacked).unwrap();
                assert_eq!(bridged, profile.pack_for(&doc, &unpacked).unwrap());
                let data = session.unpack(&bridged).unwrap();
                assert_eq!(
                    serde_json::from_str::<Value>(data).unwrap(),
                    serde_json::from_str::<Value>(payload).unwrap()
                );
                if source != target {
                    assert!(session.unpack(&wire).is_err());
                }
            }
            for other in PROFILES.into_iter().filter(|o| o != &name) {
                let wrong = Profile::named(other).unwrap();
                assert!(wrong.unpack(src, &wire).is_err());
                assert!(wrong.session(&catalog[name].to_string()).is_err());
            }
        }
    }
}
#[test]
fn reuse_rechecks_each_record_and_negotiated_limit() {
    let p = Profile::named("offer").unwrap();
    let mut peer = p.describe();
    let doc = peer.to_string();
    let s = p.session(&doc).unwrap();
    let wire = s.pack(DATA[2]).unwrap();
    assert!(s.pack(&DATA[2].replace("12000", "0")).is_err());
    assert!(s.pack(DATA[1]).is_err());
    assert_eq!(s.pack(DATA[2]).unwrap(), wire);
    peer["max_bytes"] = json!(8);
    let small = p.session(&peer.to_string()).unwrap();
    assert_eq!(small.max_bytes(), 8);
    assert_eq!(small.pack(DATA[2]), Err("payload_too_large"));
    assert_eq!(small.unpack(&wire), Err("payload_too_large"));
    assert!(Profile::named("future").is_err());
}

#[test]
fn streaming_cli_stops_on_first_bad_record() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let path = std::env::temp_dir().join(format!("anp-peer-{}.json", std::process::id()));
    let profile = Profile::named("offer").unwrap();
    let mut file = std::fs::File::create_new(&path).unwrap();
    write!(file, "{}", profile.describe()).unwrap();
    drop(file);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ai-native-protocol"))
        .args(["--profile", "offer", "pipe"])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let line = DATA[2].trim();
    write!(
        child.stdin.take().unwrap(),
        "{line}\r\n{line}\n{{}}\n{line}\n"
    )
    .unwrap();
    let result = child.wait_with_output().unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!result.status.success());
    let out = String::from_utf8(result.stdout).unwrap();
    assert_eq!(out.lines().count(), 2);
    assert!(out
        .lines()
        .all(|wire| profile.unpack("mcp@2025-11-25", wire).is_ok()));
    assert_eq!(result.stderr, b"invalid_offer\n");
}
