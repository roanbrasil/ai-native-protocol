use ai_native_protocol::negotiation::*;
fn round(limit: u64) -> Round {
    Round::new(
        serde_json::from_str(include_str!("../examples/offer.json")).unwrap(),
        "buyer".into(),
        limit,
    )
    .unwrap()
}
fn ev(sequence: u64, actor: &str, action: Action) -> Event {
    Event {
        sequence,
        actor: actor.into(),
        action,
        request_id: "r1".into(),
        offer_id: "a".into(),
        at: 100 + sequence,
    }
}
#[test]
fn replay_and_cancel() {
    let mut r = round(5);
    let accept = ev(1, "buyer", Action::Accept);
    assert_eq!(r.apply(accept.clone()), Ok(true));
    assert_eq!(r.apply(accept.clone()), Ok(false));
    assert!(r.apply(ev(1, "buyer", Action::Cancel)).is_err());
    r.apply(ev(2, "buyer", Action::Cancel)).unwrap();
    assert_eq!(r.committed_cents(), 5);
    let mut copy = round(5);
    let bytes = serde_json::to_vec(r.history()).unwrap();
    for e in serde_json::from_slice::<Vec<Event>>(&bytes).unwrap() {
        copy.apply(e).unwrap();
    }
    assert_eq!(copy.state(), r.state());
    copy.apply(ev(3, "north", Action::Complete)).unwrap();
    assert_eq!(copy.committed_cents(), 5);
    r.apply(ev(3, "north", Action::ConfirmCancellation))
        .unwrap();
    assert_eq!(r.committed_cents(), 0);
    assert!(r.apply(ev(4, "north", Action::Complete)).is_err());
}
#[test]
fn fail_closed() {
    let mut r = round(4);
    assert_eq!(
        r.apply(ev(1, "buyer", Action::Accept)),
        Err("budget_exceeded")
    );
    assert!(r.apply(ev(1, "north", Action::Accept)).is_err());
    assert!(r.apply(ev(2, "buyer", Action::Accept)).is_err());
    let mut e = ev(1, "buyer", Action::Accept);
    e.offer_id = "other".into();
    assert!(r.apply(e).is_err());
    let mut e = ev(1, "buyer", Action::Accept);
    e.at = 2000000000;
    r.apply(e).unwrap();
    assert_eq!(r.state(), State::Expired);
    assert_eq!(r.committed_cents(), 0);
}

#[test]
fn expiry_only_affects_unaccepted_offers() {
    let mut r = round(5);
    let mut late = ev(1, "north", Action::Complete);
    late.at = 2000000000;
    assert_eq!(r.apply(late.clone()), Err("invalid_transition"));
    r.apply(ev(1, "buyer", Action::Accept)).unwrap();
    late.sequence = 2;
    r.apply(late).unwrap();
    assert_eq!(r.state(), State::Completed);
    assert_eq!(r.committed_cents(), 5);
}
