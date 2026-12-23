//! Paired in-process CPU measurements. No network or storage.
use ai_native_protocol::{Profile, PROFILES};
use std::{hint::black_box, time::Instant};

fn measure(mut operation: impl FnMut() -> String) -> u128 {
    let start = Instant::now();
    for _ in 0..2000 {
        black_box(operation());
    }
    start.elapsed().as_nanos() / 2000
}

fn main() {
    let fixtures = [
        include_str!("split.json"),
        include_str!("live.json"),
        include_str!("offer.json"),
    ];
    println!("profile,binding,fresh_ns,reused_ns");
    for (name, payload) in PROFILES.into_iter().zip(fixtures) {
        let p = Profile::named(name).unwrap();
        for b in p.describe()["bindings"].as_array().unwrap() {
            let mut peer = p.describe();
            peer["bindings"] = serde_json::json!([b]);
            let doc = peer.to_string();
            let session = p.session(&doc).unwrap();
            let fresh = || p.pack_for(&doc, payload).unwrap();
            let cached = || session.pack(payload).unwrap();
            assert_eq!(fresh(), cached());
            for _ in 0..100 {
                black_box((fresh(), cached()));
            }
            let mut a = [0; 7];
            let mut c = [0; 7];
            for i in 0..7 {
                if i % 2 == 0 {
                    a[i] = measure(fresh);
                    c[i] = measure(cached)
                } else {
                    c[i] = measure(cached);
                    a[i] = measure(fresh)
                }
            }
            a.sort_unstable();
            c.sort_unstable();
            println!("{name},{},{},{}", session.binding(), a[3], c[3])
        }
    }
}
