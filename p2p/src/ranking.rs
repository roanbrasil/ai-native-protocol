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
