use ai_native_evidence::{Event, Journal};
const REPORT: &str = include_str!("../../examples/split.json");

fn replica(actor: &str) -> Journal {
    let mut journal = Journal::default();
    journal.append(actor, REPORT).unwrap();
    journal
}

#[test]
fn disconnected_peers_converge_without_resolving_votes() {
    let a = replica("alice");
    let b = replica("bob");
    let c = replica("carol");
    let mut ab = a.clone();
    ab.merge(&b.export().unwrap()).unwrap();
    assert_eq!(ab.heads().count(), 2);
    let mut left = ab.clone();
    left.merge(&c.export().unwrap()).unwrap();
    let mut right = c.clone();
    right.merge(&b.export().unwrap()).unwrap();
    right.merge(&a.export().unwrap()).unwrap();
    right.merge(&a.export().unwrap()).unwrap();
    assert_eq!(left.export(), right.export());
    assert_eq!(left.checkpoint(), right.checkpoint());
    let mut grouped = c;
    grouped.merge(&ab.export().unwrap()).unwrap();
    assert_eq!(grouped.export(), left.export());
    let next = left.append("observer", REPORT).unwrap();
    let event = left.event(&next).unwrap();
    assert_eq!((event.clock, event.parents.len()), (2, 3));
    assert_eq!(event.decision, REPORT);
    assert_eq!(left.heads().count(), 1);
    let mut reversed: Vec<Event> = serde_json::from_slice(&left.export().unwrap()).unwrap();
    reversed.reverse();
    right
        .merge(&serde_json::to_vec(&reversed).unwrap())
        .unwrap();
    assert_eq!(left.export(), right.export());
}

#[test]
fn invalid_import_is_atomic() {
    let mut a = replica("alice");
    let before = a.export().unwrap();
    let mut events: Vec<Event> = serde_json::from_slice(&replica("bob").export().unwrap()).unwrap();
    let mut invalid = events[0].clone();
    invalid.clock = 2;
    events.push(invalid);
    assert_eq!(
        a.merge(&serde_json::to_vec(&events).unwrap()),
        Err("invalid_causality")
    );
    assert_eq!(a.export().unwrap(), before);
    events[1].parents.push([0; 32]);
    assert_eq!(
        a.merge(&serde_json::to_vec(&events).unwrap()),
        Err("unknown_parent")
    );
    assert!(a
        .append("alice", &REPORT.replace("example-42", "other"))
        .is_err());
    assert!(a
        .append("alice", &REPORT.replace("needs_review", "consensus"))
        .is_err());
    assert_eq!(a.export().unwrap(), before);
}

#[test]
fn verify_odd_and_even_snapshots_and_raw_cids() {
    let mut j = Journal::default();
    assert_eq!(j.checkpoint(), None);
    let mut ids = vec![];
    for n in 1..=9 {
        ids.push(j.append(&format!("agent-{n}"), REPORT).unwrap());
        let root = j.checkpoint().unwrap();
        for &id in &ids {
            let e = j.event(&id).unwrap();
            let proof = j.prove(id).unwrap();
            assert!(proof.verify(e, root));
            let cid = e.cid().unwrap();
            assert_eq!(cid.codec(), 0x55);
            assert_eq!(cid.hash().digest(), id);
            let mut changed = e.clone();
            changed.actor.push('!');
            assert!(!proof.verify(&changed, root));
            let mut bad = root;
            bad.root[0] ^= 1;
            assert!(!proof.verify(e, bad));
        }
    }
}

#[test]
fn sample_block_is_stable() {
    let journal = replica("reviewer");
    let event = journal.event(journal.heads().next().unwrap()).unwrap();
    assert_eq!(
        event.cid().unwrap().to_string(),
        "bafkreiheg5mqepmmmap5cokiz62n4qfuwsnjxs5hucageqa3ct4thu3jr4"
    );
}

#[test]
fn incremental_repair_is_bounded_and_replayable() {
    let mut source = replica("owner");
    let mut receiver = source.clone();
    for _ in 0..32 {
        source.append("owner", REPORT).unwrap();
    }
    let full = source.export().unwrap();
    assert_eq!(source.delta(&[[9; 32]], full.len()).unwrap(), full);
    let prefix = source.clone();
    let prior = receiver.heads().copied().collect::<Vec<_>>();
    receiver
        .merge(&source.delta(&prior, full.len()).unwrap())
        .unwrap();
    source.append("owner", REPORT).unwrap();
    let heads = prefix.heads().copied().collect::<Vec<_>>();
    let delta = source.delta(&heads, 4096).unwrap();
    assert!(delta.len() < source.export().unwrap().len() / 10);
    assert_eq!(
        source.delta(&heads, delta.len() - 1),
        Err("budget_exceeded")
    );
    receiver.merge(&delta).unwrap();
    receiver.merge(&delta).unwrap();
    assert_eq!(source.checkpoint(), receiver.checkpoint());
    assert_eq!(
        source
            .delta(&receiver.heads().copied().collect::<Vec<_>>(), 2)
            .unwrap(),
        b"[]"
    );
}
