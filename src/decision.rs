//! Standalone validator for the report-only AAP decision profile.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Vote {
    agent: String,
    model: String,
    label: String,
    vote: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    protocol: String,
    version: String,
    kind: String,
    thread: String,
    verified: bool,
    status: String,
    winner: Option<String>,
    ballots: Vec<Vote>,
}

pub(super) fn validate(bytes: &[u8]) -> Result<(), ()> {
    let report: Report = serde_json::from_slice(bytes).map_err(|_| ())?;
    let votes = &report.ballots;
    let labels: &[&str] = match votes.len() {
        2 => &["A", "B"],
        3 => &["A", "B", "C"],
        _ => return Err(()),
    };
    if report.protocol != "AAP"
        || report.version != "0.1"
        || report.kind != "debate.decision"
        || report.verified
        || report.thread.trim().is_empty()
    {
        return Err(());
    }
    for (i, ballot) in votes.iter().enumerate() {
        if ballot.label != labels[i]
            || ballot.agent.trim().is_empty()
            || ballot.model.trim().is_empty()
            || votes[..i]
                .iter()
                .any(|other| other.agent == ballot.agent && other.model == ballot.model)
        {
            return Err(());
        }
        match ballot.vote.as_deref() {
            None | Some("ABSTAIN") => (),
            Some(v) if labels.contains(&v) => (),
            _ => return Err(()),
        }
    }
    let unanimous = labels
        .iter()
        .copied()
        .find(|&candidate| votes.iter().all(|b| b.vote.as_deref() == Some(candidate)));
    match (unanimous, report.status.as_str(), report.winner.as_deref()) {
        (None, "needs_review", None) => Ok(()),
        (Some(chosen), "consensus", Some(winner)) if chosen == winner => Ok(()),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consensus_requires_distinct_voters() {
        let mut report: serde_json::Value =
            serde_json::from_str(include_str!("../examples/split.json")).unwrap();
        report["ballots"][0]["vote"] = "A".into();
        report["status"] = "consensus".into();
        report["winner"] = "A".into();
        assert!(validate(report.to_string().as_bytes()).is_ok());
        report["ballots"][1]["vote"] = "ABSTAIN".into();
        assert!(validate(report.to_string().as_bytes()).is_err());
        report["ballots"][1]["vote"] = "A".into();
        report["ballots"][1]["agent"] = "reviewer".into();
        report["ballots"][1]["model"] = "alpha".into();
        assert!(validate(report.to_string().as_bytes()).is_err());
    }
}
