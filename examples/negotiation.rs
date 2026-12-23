use ai_native_protocol::negotiation::{Action, Event, Offer, Round};
fn main() {
    let offer: Offer = serde_json::from_str(include_str!("offer.json")).unwrap();
    let mut r = Round::new(offer, "requester".into(), 10).unwrap();
    for (i, (actor, action)) in [
        ("requester", Action::Accept),
        ("requester", Action::Cancel),
        ("north", Action::ConfirmCancellation),
    ]
    .into_iter()
    .enumerate()
    {
        let e = Event {
            sequence: i as u64 + 1,
            request_id: "r1".into(),
            offer_id: "a".into(),
            actor: actor.into(),
            at: 1900000000 + i as u64,
            action,
        };
        r.apply(e).unwrap();
        println!(
            "{}",
            serde_json::json!({"state":r.state(),"committed_cents":r.committed_cents()})
        );
    }
}
