use ai_native_protocol::Profile;
use serde_json::Value;
#[test]
fn published_vectors() {
    let profile = Profile::aap().unwrap();
    let sample = include_str!("../examples/split.json");
    let vectors: Vec<Value> =
        serde_json::from_str(include_str!("../examples/negotiation.json")).unwrap();
    for case in vectors {
        let mut peer = profile.describe();
        peer.as_object_mut()
            .unwrap()
            .extend(case["patch"].as_object().unwrap().clone());
        let packed = profile.pack_for(&peer.to_string(), sample);
        if let Some(error) = case["error"].as_str() {
            assert_eq!(packed.unwrap_err(), error)
        } else {
            let binding = peer["bindings"][0].as_str().unwrap();
            let data = profile.unpack(binding, &packed.unwrap()).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&data).unwrap(),
                serde_json::from_str::<Value>(sample).unwrap()
            );
        }
    }
}
