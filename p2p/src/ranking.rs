//! Optional local ordering over an already authorized candidate set.
use crate::PeerId;
use std::collections::BTreeMap;

pub struct Ontology {
    pub revision: String,
    /// Exact localized names mapped to stable operation IDs.
    pub aliases: BTreeMap<String, String>,
}

#[derive(Clone, Copy)]
pub struct Vector<'a> {
    /// Immutable model, tokenizer and preprocessing revision.
    pub space: &'a str,
    pub values: &'a [f32],
}
pub struct Offer<'a> {
    pub peer: PeerId,
    pub ontology: &'a str,
    pub operation: &'a str,
    pub region: &'a str,
    pub micros: u64,
    pub latency_ms: u64,
    pub vector: Option<Vector<'a>>,
}
pub struct Request<'a> {
    pub intent: &'a str,
    pub region: &'a str,
    pub max_micros: u64,
    pub max_ms: u64,
    pub vector: Option<Vector<'a>>,
}
fn similarity(a: &Vector<'_>, b: &Vector<'_>) -> Option<f64> {
    if a.space.trim().is_empty()
        || a.space != b.space
        || a.values.len() != b.values.len()
        || a.values.len() > 8192
    {
        return None;
    }
    let (mut dot, mut left, mut right) = (0., 0., 0.);
    for (&x, &y) in a.values.iter().zip(b.values) {
        let (x, y) = (f64::from(x), f64::from(y));
        dot += x * y;
        left += x * x;
        right += y * y;
    }
    let value = dot / (left * right).sqrt();
    value.is_finite().then_some(value.clamp(-1., 1.))
}
impl Ontology {
    /// Unknown concepts abstain. Similarity may order eligible offers only.
    pub fn rank(&self, q: &Request<'_>, offers: &[Offer<'_>]) -> Vec<PeerId> {
        let Some(op) = self.aliases.get(q.intent) else {
            return vec![];
        };
        if op.trim().is_empty()
            || self.revision.trim().is_empty()
            || q.region.trim().is_empty()
            || q.intent.trim().is_empty()
        {
            return vec![];
        }
        let mut rows: Vec<_> = offers
            .iter()
            .filter(|o| {
                o.operation == op
                    && o.ontology == self.revision
                    && o.region == q.region
                    && o.micros <= q.max_micros
                    && o.latency_ms <= q.max_ms
            })
            .filter_map(|o| {
                let score = match &q.vector {
                    None => 0.,
                    Some(v) => similarity(v, o.vector.as_ref()?)?,
                };
                Some((score, o.micros, o.latency_ms, o.peer))
            })
            .collect();
        rows.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| (a.1, a.2, a.3).cmp(&(b.1, b.2, b.3)))
        });
        let mut seen = std::collections::HashSet::new();
        rows.into_iter()
            .map(|row| row.3)
            .filter(|id| seen.insert(*id))
            .collect()
    }
}

/// Trusted local ontology entry, not a remote provider advertisement.
pub struct Concept<'a> {
    pub alias: &'a str,
    pub revision: &'a str,
    pub vector: Vector<'a>,
}
pub struct Suggestion<'a> {
    pub operation: &'a str,
    pub score: f64,
    pub peers: Vec<PeerId>,
}
impl Ontology {
    /// Suggest only. Callers must authenticate, check live offers and authorize separately.
    pub fn discover<'a>(
        &'a self,
        q: &Request<'_>,
        concepts: &[Concept<'_>],
        authorized: &[Offer<'_>],
        minimum: f64,
        margin: f64,
    ) -> Option<Suggestion<'a>> {
        if self.revision.trim().is_empty()
            || q.intent.trim().is_empty()
            || !(0.0..=1.0).contains(&minimum)
            || !(0.0..=1.0).contains(&margin)
            || concepts.len() > 4096
        {
            return None;
        }
        let (alias, operation, score) = if let Some(op) = self.aliases.get(q.intent) {
            (q.intent, op.as_str(), 1.0)
        } else {
            let query = q.vector.as_ref()?;
            let mut scores = BTreeMap::new();
            for c in concepts {
                if c.revision != self.revision || c.alias.trim().is_empty() {
                    return None;
                }
                let op = self.aliases.get(c.alias)?.as_str();
                let score = similarity(query, &c.vector)?;
                let entry = scores.entry(op).or_insert((c.alias, score));
                if score > entry.1 {
                    *entry = (c.alias, score)
                }
            }
            let (&op, &(alias, best)) = scores.iter().max_by(|a, b| a.1 .1.total_cmp(&b.1 .1))?;
            if best < minimum
                || scores
                    .iter()
                    .any(|(&other, &(_, s))| other != op && (best == s || best - s < margin))
            {
                return None;
            }
            (alias, op, best)
        };
        // Rank only the selected operation. Never substitute another operation on denial.
        let peers = self.rank(
            &Request {
                intent: alias,
                ..*q
            },
            authorized,
        );
        (!peers.is_empty()).then_some(Suggestion {
            operation,
            score,
            peers,
        })
    }
}
