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
    let mut addresses = std::env::args().skip(1).collect::<Vec<_>>();
    let mut data = Vec::new();
    let replay = if addresses.last().is_some_and(|arg| arg == "--replay") {
        addresses.pop();
        use std::io::Read;
        std::io::stdin()
            .take(256 * 65 + 1)
            .read_to_end(&mut data)
            .unwrap();
        Some(parse_trace(&data).expect("invalid replay"))
    } else {
        None
    };
    let identity = Keypair::generate_ed25519();
    let mut swarm = build(identity.clone(), Options::default()).unwrap();
    let mut connected = false;
    let mut expected = None;
    for arg in addresses {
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
        if let Some(chunks) = replay {
            let mut bulk = control.open_stream(peer, echo.clone()).await.unwrap();
            let file = include_bytes!("../../assets/ai-native-protocol.png");
            let (output, asset) = tokio::join!(
                transfer(&mut channel, chunks.into_iter()),
                transfer(&mut bulk, file.chunks(4096))
            );
            println!("model {output}\nfile {asset}");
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

fn parse_trace(mut input: &[u8]) -> Option<Vec<&[u8]>> {
    let mut chunks = Vec::new();
    while let Some((&len, rest)) = input.split_first() {
        if !(1..=64).contains(&len) || chunks.len() == 256 || rest.len() < len as usize {
            return None;
        }
        let (chunk, tail) = rest.split_at(len as usize);
        chunks.push(chunk);
        input = tail;
    }
    (chunks.len() >= 2).then_some(chunks)
}

async fn transfer<'a>(
    stream: &mut libp2p::Stream,
    chunks: impl Iterator<Item = &'a [u8]>,
) -> String {
    use std::time::Instant;
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let started = Instant::now();
    let producer = async move {
        for chunk in chunks {
            let slot = tx.reserve().await.unwrap();
            slot.send((Instant::now(), chunk));
        }
    };
    let consumer = async {
        let mut waits = Vec::new();
        let mut rtts = Vec::new();
        let mut bytes = 0;
        while let Some((queued, chunk)) = rx.recv().await {
            let start = Instant::now();
            waits.push(start.duration_since(queued).as_nanos());
            write_frame(stream, chunk).await.unwrap();
            let reply = read_frame(stream).await.unwrap();
            rtts.push(start.elapsed().as_nanos());
            assert!(reply == chunk, "echo mismatch");
            bytes += chunk.len();
        }
        let rate = bytes as f64 / started.elapsed().as_secs_f64();
        format!(
            "frames={} bytes={bytes} bytes_per_sec={rate:.0} {} {}",
            waits.len(),
            stats("queue", waits),
            stats("rtt", rtts)
        )
    };
    tokio::join!(producer, consumer).1
}

fn stats(name: &str, mut values: Vec<u128>) -> String {
    values.sort_unstable();
    [500, 950, 990, 999]
        .map(|p| {
            let us = values[(values.len() * p).div_ceil(1000) - 1] as f64 / 1000.;
            format!(
                "{name}_p{}_us={us:.1}",
                if p == 999 {
                    "99.9".to_owned()
                } else {
                    (p / 10).to_string()
                }
            )
        })
        .join(" ")
}

#[test]
fn replay_limits() {
    assert!(parse_trace(&[1, 1]).is_none());
    assert!(parse_trace(&[1, 1, 0]).is_none());
    assert!(parse_trace(&[1, 1, 2, 3]).is_none());
    assert!(parse_trace(&[1, 1].repeat(257)).is_none());
    assert!(parse_trace(&[65; 132]).is_none());
    assert_eq!(parse_trace(&[1, 1].repeat(256)).unwrap().len(), 256);
}
