//! Supply query, review and translation embeddings on three whitespace-separated rows.
use ai_native_p2p::{ranking::*, PeerId};
use std::io::{self, Read};
fn main() {
    let mut text = String::new();
    io::stdin()
        .take(1024 * 1024)
        .read_to_string(&mut text)
        .unwrap();
    assert!(text.len() < 1024 * 1024);
    let rows: Vec<Vec<f32>> = text
        .lines()
        .map(|line| {
            line.split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(rows.len(), 3);
    let vector = |i: usize| Vector {
        space: "demo/same-batch",
        values: rows[i].as_slice(),
    };
    let ontology = Ontology {
        revision: "r1".into(),
        aliases: [
            ("review".into(), "code.review".into()),
            ("translate".into(), "text.translate".into()),
        ]
        .into(),
    };
    let concepts = [
        Concept {
            alias: "review",
            revision: "r1",
            vector: vector(1),
        },
        Concept {
            alias: "translate",
            revision: "r1",
            vector: vector(2),
        },
    ];
    let candidates = ["code.review", "text.translate"].map(|operation| Offer {
        peer: PeerId::random(),
        operation,
        ontology: "r1",
        region: "CA",
        micros: 10,
        latency_ms: 4,
        vector: Some(vector(if operation == "code.review" { 1 } else { 2 })),
    });
    let q = Request {
        intent: "Quem pode revisar uma alteração no código?",
        region: "CA",
        max_micros: 10,
        max_ms: 5,
        vector: Some(vector(0)),
    };
    if let Some(s) = ontology.discover(&q, &concepts, &candidates, 0.60, 0.10) {
        println!(
            "operation={} score={:.4} candidates={}",
            s.operation,
            s.score,
            s.peers.len()
        )
    } else {
        println!("abstained")
    }
}
