//! Controlled loopback load. Each transport uses a single authenticated connection.
use ai_native_p2p::{admission::Lane, scheduler::Scheduler};
use ai_native_p2p::{binary, build, Options, StreamProtocol};
use ai_native_protocol::binary::{compact::Policy, Registry};
use futures::{stream::FuturesUnordered, AsyncReadExt, AsyncWriteExt, StreamExt};
use libp2p::{identity::Keypair, multiaddr::Protocol, swarm::SwarmEvent};
use std::time::{Duration, Instant};

const INPUTS: [&str; 3] = [
    include_str!("../../examples/split.json"),
    include_str!("../../examples/live.json"),
    include_str!("../../examples/offer.json"),
];
async fn transfer(addr: &str, count: u32, policy: Policy) {
    let mut a = build(Keypair::generate_ed25519(), Options::default()).unwrap();
    let mut b = build(Keypair::generate_ed25519(), Options::default()).unwrap();
    let peer = *b.local_peer_id();
    let sender = *a.local_peer_id();
    let mut control = b.behaviour().channels.new_control();
    let protocols = binary::v2::STREAMS;
    let mut receivers = protocols.clone().map(|p| control.accept(p).unwrap());
    let client = a.behaviour().channels.new_control();
    b.listen_on(addr.parse().unwrap()).unwrap();
    loop {
        if let SwarmEvent::NewListenAddr { address, .. } = b.select_next_some().await {
            a.dial(address.with(Protocol::P2p(peer))).unwrap();
            break;
        }
    }
    loop {
        tokio::select! {_=b.select_next_some()=>{},event=a.select_next_some()=>if let SwarmEvent::ConnectionEstablished{peer_id,..}=event{assert_eq!(peer_id,peer);break}}
    }
    let reg = Registry::standard().unwrap();

    let work = async {
        // Keep all three streams open before sending any records.
        let connections =
            futures::future::join_all(protocols.into_iter().zip(receivers.iter_mut()).map(
                |(p, incoming): (StreamProtocol, _)| {
                    let mut c = client.clone();
                    async move {
                        let (out, other) = tokio::join!(c.open_stream(peer, p), incoming.next());
                        let (id, input) = other.unwrap();
                        assert_eq!(id, sender);
                        (out.unwrap(), input)
                    }
                },
            ))
            .await;
        let mut sockets = Vec::new();
        for (i, (mut out, mut input)) in connections.into_iter().enumerate() {
            let code = i as u8 + 1;
            let (tx, rx) = tokio::join!(
                binary::v2::negotiate(&mut out, &reg, code, policy),
                binary::v2::negotiate(&mut input, &reg, code, policy)
            );
            sockets.push(Some((out, input, tx.unwrap(), rx.unwrap(), Vec::new())));
        }
        let payloads = [
            INPUTS[0].replace("example-42", &"example-42".repeat(90)),
            live_fixture(),
            INPUTS[2].to_owned(),
        ];
        let mut scheduler = Scheduler::new(2, 65536, Duration::from_millis(5)).unwrap();
        let mut inflight = FuturesUnordered::new();
        let mut latencies: [Vec<u128>; 3] = Default::default();
        let mut queued: [Vec<u128>; 3] = Default::default();
        let mut sizes = [0; 3];
        let mut flags = [0; 3];
        let lanes = [Lane::Bulk, Lane::Tokens, Lane::Control];
        let rounds = count + 100;
        for i in 0..3 {
            scheduler
                .submit(
                    lanes[i],
                    i as u32 + 1,
                    payloads[i].len(),
                    (1u32, Instant::now()),
                )
                .unwrap();
        }
        loop {
            while let Some(job) = scheduler.dispatch() {
                let i = job.channel as usize - 1;
                let (mut out, mut input, tx, rx, mut buf) = sockets[i].take().unwrap();
                let payload = &payloads[i];
                inflight.push(async move {
                    let (seq, enqueued) = job.item;
                    let start = Instant::now();
                    let sender = async {
                        let frame = tx.encode(job.channel, payload).unwrap();
                        binary::send(&mut out, &frame).await.unwrap();
                        out.flush().await.unwrap();
                        let mut ack = [0; 4];
                        out.read_exact(&mut ack).await.unwrap();
                        assert_eq!(u32::from_be_bytes(ack), seq);
                        (16 + frame.body.len(), frame.header[3])
                    };
                    let receiver = async {
                        binary::receive(&mut input, &mut buf).await.unwrap();
                        let record = rx.decode(job.channel, &buf).unwrap();
                        assert!(!record.is_empty());
                        input.write_all(&seq.to_be_bytes()).await.unwrap();
                        input.flush().await.unwrap()
                    };
                    let (stats, ()) = tokio::join!(sender, receiver);
                    (
                        job.ticket,
                        i,
                        seq,
                        (out, input, tx, rx, buf),
                        start.elapsed(),
                        start.duration_since(enqueued),
                        stats,
                    )
                });
            }
            let Some((ticket, i, seq, socket, rtt, wait, (size, tag))) = inflight.next().await
            else {
                break;
            };
            sockets[i] = Some(socket);
            assert!(scheduler.finish(ticket, Some(rtt)));
            if seq > 100 {
                latencies[i].push(rtt.as_nanos());
                queued[i].push(wait.as_nanos());
                sizes[i] = size;
                flags[i] = tag;
            }
            if seq < rounds {
                scheduler
                    .submit(
                        lanes[i],
                        i as u32 + 1,
                        payloads[i].len(),
                        (seq + 1, Instant::now()),
                    )
                    .unwrap()
            }
        }
        assert_eq!(scheduler.reserved(), 0);
        for i in 0..3 {
            assert_eq!(latencies[i].len(), count as usize);
            let mode = if policy.zstd {
                "auto"
            } else if policy.msgpack {
                "packed"
            } else {
                "json"
            };
            println!(
                "{addr} {mode} code={} bytes={} tag={} rounds={count} rtt_us={} queue_us={}",
                i + 1,
                sizes[i],
                flags[i],
                stats(&mut latencies[i]),
                stats(&mut queued[i])
            );
        }
    };
    tokio::pin!(work);
    loop {
        tokio::select! {
         _=&mut work=>break,
         event=a.select_next_some()=>assert!(!matches!(event,SwarmEvent::ConnectionEstablished{..}|SwarmEvent::ConnectionClosed{..})),
         _=b.select_next_some()=>{}
        }
    }
}
fn stats(times: &mut [u128]) -> String {
    times.sort_unstable();
    [500, 950, 990, 999]
        .map(|p| {
            format!(
                "{:.1}",
                times[(times.len() * p).div_ceil(1000) - 1] as f64 / 1000.
            )
        })
        .join("/")
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let count = std::env::args()
        .nth(1)
        .unwrap_or("10000".into())
        .parse()
        .unwrap();
    assert!((1000..=1000000).contains(&count));
    for addr in ["/ip4/127.0.0.1/tcp/0", "/ip4/127.0.0.1/udp/0/quic-v1"] {
        for policy in [Policy::default(), Policy::PACKED, Policy::AUTO] {
            tokio::time::timeout(Duration::from_secs(600), transfer(addr, count, policy))
                .await
                .unwrap();
        }
    }
}
fn live_fixture() -> String {
    let events = (1..=160)
        .map(|i| {
            let kind = if i == 1 {
                "started"
            } else if i == 160 {
                "completed"
            } else {
                "tool"
            };
            format!(r#"{{"seq":{i},"step":0,"ms":{i},"kind":"{kind}"}}"#)
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"protocol":"ai-native/live/0.1","run":"demo","agents":["local"],"events":[{events}]}}"#
    )
}
