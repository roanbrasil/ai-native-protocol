use ai_native_evidence::Journal;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let sample = include_str!("../../examples/split.json");
    let mut a = Journal::default();
    let mut b = Journal::default();
    let id = a.append("reviewer", sample)?;
    b.append("planner", sample)?;
    let offline = a.export()?;
    a.merge(&b.export()?)?;
    b.merge(&offline)?;
    assert_eq!(a.checkpoint(), b.checkpoint());
    let checkpoint = b.checkpoint().ok_or("empty snapshot")?;
    let proof = a.prove(id).ok_or("missing proof")?;
    let event = a.event(&id).ok_or("missing event")?;
    assert!(proof.verify(event, checkpoint));
    eprintln!(
        "heads={} inclusion=true CID={}",
        a.heads().count(),
        event.cid()?
    );
    use std::io::Write;
    std::io::stdout().write_all(&event.block()?)?;
    Ok(())
}
