use ai_native_p2p::{ranking::*, PeerId};
#[test]
fn offline_multilingual_fixture() {
    let names = ["review decision", "réviser la décision", "revisar decisão"];
    let ontology = Ontology {
        revision: "r1".into(),
        aliases: names
            .iter()
            .map(|x| (x.to_string(), "review".to_string()))
            .collect(),
    };
    let (a, b) = (PeerId::random(), PeerId::random());
    let mut offers = [
        Offer {
            peer: a,
            ontology: "r1",
            operation: "review",
            region: "CA",
            micros: 1,
            latency_ms: 2,
            vector: Some(Vector {
                space: "v1",
                values: &[0., 1.],
            }),
        },
        Offer {
            peer: b,
            ontology: "r1",
            operation: "review",
            region: "CA",
            micros: 2,
            latency_ms: 3,
            vector: Some(Vector {
                space: "v1",
                values: &[1., 0.],
            }),
        },
    ];
    for intent in names {
        let q = Request {
            intent,
            region: "CA",
            max_micros: 2,
            max_ms: 3,
            vector: None,
        };
        assert_eq!(ontology.rank(&q, &offers), vec![a, b]);
        let mut q = Request {
            vector: Some(Vector {
                space: "v1",
                values: &[1., 0.],
            }),
            ..q
        };
        assert_eq!(ontology.rank(&q, &offers), vec![b, a]);
        q.vector.as_mut().unwrap().space = "v2";
        assert!(ontology.rank(&q, &offers).is_empty());
        offers[1].vector.as_mut().unwrap().space = "v2";
        assert_eq!(ontology.rank(&q, &offers), vec![b]);
        for (region, max_ms, max_micros) in [("FR", 3, 2), ("CA", 2, 2), ("CA", 3, 1)] {
            assert!(ontology
                .rank(
                    &Request {
                        region,
                        max_ms,
                        max_micros,
                        ..q
                    },
                    &offers
                )
                .is_empty());
        }
        offers[1].vector.as_mut().unwrap().space = "v1";
        assert!(ontology
            .rank(
                &Request {
                    intent: "unknown",
                    ..q
                },
                &offers
            )
            .is_empty());
    }
}
