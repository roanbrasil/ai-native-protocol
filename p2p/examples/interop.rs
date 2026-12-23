//! Loopback-only Go interoperability test. Addresses come from interop/check.py.
use ai_native_p2p::{build, read_frame, write_frame, Options, StreamProtocol, CAPABILITIES};
use ai_native_protocol::Profile;
use futures::StreamExt;
use libp2p::{identity::Keypair, multiaddr::Protocol, swarm::SwarmEvent, Multiaddr};
use std::time::Duration;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tokio::time::timeout(Duration::from_secs(120), run())
        .await
        .unwrap()
}
async fn run() {
    let identity = Keypair::generate_ed25519();
    let mut swarm = build(identity.clone(), Options::default()).unwrap();
    let mut connected = false;
    let mut expected = None;
    for arg in std::env::args().skip(1) {
        let mut addr: Multiaddr = arg.parse().unwrap();
        let Some(Protocol::P2p(id)) = addr.pop() else {
            panic!("missing peer")
        };
        assert_eq!(*expected.get_or_insert(id), id);
        assert!(
            matches!(addr.iter().collect::<Vec<_>>().as_slice(),[Protocol::Ip4(ip),Protocol::Udp(_),Protocol::QuicV1]|[Protocol::Ip4(ip),Protocol::Tcp(_)] if ip.is_loopback())
        );
        let transport = addr.to_string();
        swarm.dial(addr.with(Protocol::P2p(id))).unwrap();
        let dial = async {
            loop {
                match swarm.select_next_some().await {
                    SwarmEvent::ConnectionEstablished {
                        peer_id, endpoint, ..
                    } => {
                        assert_eq!(peer_id, id);
                        assert_eq!(
                            endpoint.get_remote_address().iter().nth(1),
                            transport.parse::<Multiaddr>().unwrap().iter().nth(1)
                        );
                        break true;
                    }
                    SwarmEvent::OutgoingConnectionError { .. } => break false,
                    _ => {}
                }
            }
        };
        if tokio::time::timeout(Duration::from_millis(1500), dial)
            .await
            .unwrap_or(false)
        {
            connected = true;
            println!("connected {transport}");
            break;
        }
        println!("fallback");
        swarm = build(identity.clone(), Options::default()).unwrap();
    }
    assert!(connected);
    let peer = expected.unwrap();
    let mut control = swarm.behaviour().channels.new_control();
    let work = async {
        let echo = StreamProtocol::new("/example.org/echo/1");
        let mut more = control.clone();
        let started = std::time::Instant::now();
        let (a, b) = tokio::join!(
            control.open_stream(peer, CAPABILITIES),
            more.open_stream(peer, echo.clone())
        );
        println!("negotiation_us={}", started.elapsed().as_micros());
        let mut caps = a.unwrap();
        let mut channel = b.unwrap();
        let doc = String::from_utf8(read_frame(&mut caps).await.unwrap()).unwrap();
        Profile::aap().unwrap().select_peer(&doc).unwrap();
        assert!(control
            .open_stream(peer, StreamProtocol::new("/example.org/echo/99"))
            .await
            .is_err());
        let cancelled = control.open_stream(peer, echo.clone()).await.unwrap();
        drop(cancelled);
        for data in [&b"A"[..], b"BC"] {
            write_frame(&mut channel, data).await.unwrap();
        }
        for data in [&b"A"[..], b"BC"] {
            assert_eq!(read_frame(&mut channel).await.unwrap(), data);
        }
        if let Ok(value) = std::env::var("ANP_ROUNDS") {
            let rounds: usize = value.parse().unwrap();
            assert!((1000..=100000).contains(&rounds));
            let mut bulk = control.open_stream(peer, echo).await.unwrap();
            let (tokens, files) = tokio::join!(
                measure(&mut channel, 64, rounds),
                measure(&mut bulk, 65536, rounds)
            );
            println!("{tokens}\n{files}");
        }
    };
    tokio::pin!(work);
    loop {
        tokio::select! {_= &mut work=>break,_=swarm.select_next_some()=>{}}
    }
}

async fn measure(stream: &mut libp2p::Stream, size: usize, rounds: usize) -> String {
    use std::time::Instant;
    let mut data = vec![17; size];
    let mut times = Vec::with_capacity(rounds);
    for i in 0..rounds + 32 {
        data[..8].copy_from_slice(&(i as u64).to_be_bytes());
        let start = Instant::now();
        write_frame(stream, &data).await.unwrap();
        let reply = read_frame(stream).await.unwrap();
        let elapsed = start.elapsed().as_nanos();
        assert_eq!(reply, data);
        if i >= 32 {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    let percentile = |p: usize| times[(rounds * p).div_ceil(1000) - 1] as f64 / 1000.;
    let rate = 1e9 * rounds as f64 / times.iter().sum::<u128>() as f64;
    format!("bytes={size} rounds={rounds} request_rate={rate:.1} p50_us={:.1} p95_us={:.1} p99_us={:.1} p999_us={:.1}",percentile(500),percentile(950),percentile(990),percentile(999))
}
