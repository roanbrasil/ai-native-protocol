//! Controlled loopback load. Each transport uses a single authenticated connection.
use ai_native_p2p::{binary, build, Options, StreamProtocol};
use ai_native_protocol::binary::Registry;
use futures::{
    io::{BufReader, BufWriter},
    AsyncReadExt, AsyncWriteExt, StreamExt,
};
use libp2p::{identity::Keypair, multiaddr::Protocol, swarm::SwarmEvent};
use std::time::{Duration, Instant};

const INPUTS: [&str; 3] = [
    include_str!("../../examples/split.json"),
    include_str!("../../examples/live.json"),
    include_str!("../../examples/offer.json"),
];
async fn transfer(addr: &str, count: u32, compression: bool) {
    let mut a = build(Keypair::generate_ed25519(), Options::default()).unwrap();
    let mut b = build(Keypair::generate_ed25519(), Options::default()).unwrap();
    let peer = *b.local_peer_id();
    let sender = *a.local_peer_id();
    let mut control = b.behaviour().channels.new_control();
    let protocols = [binary::DECISION, binary::LIVE, binary::OFFER];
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
    let start = Instant::now();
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
        let results = futures::future::join_all(connections.into_iter().enumerate().map(
            |(i, (mut out, mut input))| {
                let reg = &reg;
                async move {
                    let code = i as u8 + 1;
                    let payload = INPUTS[i];
                    let n = count / 3 + u32::from((i as u32) < count % 3);
                    let send = async {
                        let codec = binary::negotiate(&mut out, reg, code, compression)
                            .await
                            .unwrap();
                        let mut writer = BufWriter::with_capacity(32768, &mut out);
                        let mut bytes = 0u64;
                        for id in 1..=n {
                            let frame = codec.encode(id, payload).unwrap();
                            bytes += (16 + frame.body.len()) as u64;
                            binary::send(&mut writer, &frame).await.unwrap();
                        }
                        writer.flush().await.unwrap();
                        let mut ack = [0; 4];
                        out.read_exact(&mut ack).await.unwrap();
                        assert_eq!(u32::from_be_bytes(ack), n);
                        bytes
                    };
                    let recv = async {
                        let codec = binary::negotiate(&mut input, reg, code, compression)
                            .await
                            .unwrap();
                        let mut reader = BufReader::new(&mut input);
                        let mut buf = Vec::new();
                        for id in 1..=n {
                            binary::receive(&mut reader, &mut buf).await.unwrap();
                            assert_eq!(codec.decode(id, &buf).unwrap(), payload)
                        }
                        input.write_all(&n.to_be_bytes()).await.unwrap();
                        input.flush().await.unwrap();
                    };
                    tokio::join!(send, recv).0
                }
            },
        ))
        .await;
        results.into_iter().sum::<u64>()
    };
    tokio::pin!(work);
    let bytes = loop {
        tokio::select! {
        bytes=&mut work=>break bytes,
        event=a.select_next_some()=>assert!(!matches!(event,SwarmEvent::ConnectionEstablished{..}|SwarmEvent::ConnectionClosed{..})),
        _=b.select_next_some()=>{}
        }
    };
    let seconds = start.elapsed().as_secs_f64();
    println!("{addr} zlib={compression} records={count} frame_bytes={bytes} seconds={seconds:.3} records_per_sec={:.0}",count as f64/seconds);
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let n = std::env::args()
        .nth(1)
        .unwrap_or("300".into())
        .parse()
        .unwrap();
    assert!((3..=10000000).contains(&n));
    for addr in ["/ip4/127.0.0.1/tcp/0", "/ip4/127.0.0.1/udp/0/quic-v1"] {
        for compress in [false, true] {
            tokio::time::timeout(Duration::from_secs(600), transfer(addr, n, compress))
                .await
                .unwrap();
        }
    }
}
