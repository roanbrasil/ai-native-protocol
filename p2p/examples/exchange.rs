//! Single-use loopback exchange. No persistent identity or delivery storage.
use ai_native_p2p::{
    build, read_frame, write_frame, Options, CAPABILITIES, DECISIONS, LIVE_RUNS, SERVICE_OFFERS,
};
use ai_native_protocol::Profile;
use futures::StreamExt;
use libp2p::{identity::Keypair, multiaddr::Protocol, swarm::SwarmEvent, Multiaddr};
use std::{
    error::Error,
    io::{self, Read, Write},
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let ms = std::env::var("ANP_EXCHANGE_TIMEOUT_MS")
        .unwrap_or_else(|_| "90000".into())
        .parse::<u64>()?;
    tokio::time::timeout(Duration::from_millis(ms), run()).await?
}
async fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (name, args) = match args.as_slice() {
        [flag, name, rest @ ..] if flag == "--profile" => (name.as_str(), rest),
        rest => ("decision", rest),
    };
    let [command, param] = args else {
        return Err("usage: exchange receive quic|tcp OR exchange send MULTIADDR".into());
    };
    let profile = Profile::named(name)?;
    let protocol = match name {
        "decision" => DECISIONS,
        "live" => LIVE_RUNS,
        "offer" => SERVICE_OFFERS,
        _ => return Err("unknown profile".into()),
    };
    let mut swarm = build(Keypair::generate_ed25519(), Options::default())?;
    let mut control = swarm.behaviour().channels.new_control();
    if command == "receive" {
        let mut capabilities = control.accept(CAPABILITIES)?;
        let mut records = control.accept(protocol)?;
        let addr = match param.as_str() {
            "tcp" => "/ip4/127.0.0.1/tcp/0",
            "quic" => "/ip4/127.0.0.1/udp/0/quic-v1",
            _ => return Err("expected tcp or quic".into()),
        };
        swarm.listen_on(addr.parse()?)?;
        loop {
            if let SwarmEvent::NewListenAddr { address, .. } = swarm.select_next_some().await {
                eprintln!("{}/p2p/{}", address, swarm.local_peer_id());
                break;
            }
        }
        let receive = async {
            let (peer, mut offer) = capabilities.next().await.ok_or("capabilities closed")?;
            let doc = profile.describe().to_string();
            write_frame(&mut offer, doc.as_bytes()).await?;
            let (sender, mut stream) = records.next().await.ok_or("records closed")?;
            if peer != sender {
                return Err("peer mismatch".into());
            }
            let binding = String::from_utf8(read_frame(&mut stream).await?)?;
            let wire = String::from_utf8(read_frame(&mut stream).await?)?;
            let payload = profile.unpack(&binding, &wire)?;
            writeln!(io::stdout(), "{}", payload)?;
            io::stdout().flush()?;
            write_frame(&mut stream, b"validated").await?;
            if read_frame(&mut stream).await? != b"done" {
                return Err("missing completion".into());
            }
            Ok::<_, Box<dyn Error + Send + Sync>>(peer)
        };
        tokio::pin!(receive);
        let remote = loop {
            tokio::select! {result=&mut receive=>break result?,_=swarm.select_next_some()=>{}}
        };
        if swarm.disconnect_peer_id(remote).is_ok() {
            loop {
                let event = swarm.select_next_some().await;
                if matches!(event,SwarmEvent::ConnectionClosed{peer_id,..} if peer_id==remote) {
                    break;
                }
            }
        }
        return Ok(());
    }
    if command != "send" {
        return Err("expected send or receive".into());
    }
    let address: Multiaddr = param.parse()?;
    let protocols: Vec<_> = address.iter().collect();
    let peer = match protocols.as_slice() {
        [Protocol::Ip4(ip), Protocol::Tcp(_), Protocol::P2p(peer)]
        | [Protocol::Ip4(ip), Protocol::Udp(_), Protocol::QuicV1, Protocol::P2p(peer)]
            if ip.is_loopback() =>
        {
            *peer
        }
        _ => return Err("expected loopback address with receiver PeerId".into()),
    };
    let mut payload = String::new();
    io::stdin()
        .take(ai_native_protocol::LIMIT as u64 + 1)
        .read_to_string(&mut payload)?;
    profile.pack_for(&profile.describe().to_string(), &payload)?;
    swarm.dial(address)?;
    loop {
        match swarm.select_next_some().await {
            SwarmEvent::ConnectionEstablished { peer_id, .. } if peer_id == peer => break,
            SwarmEvent::OutgoingConnectionError { error, .. } => return Err(error.into()),
            _ => {}
        }
    }
    let send = async {
        let mut offer = control.open_stream(peer, CAPABILITIES).await?;
        let doc = String::from_utf8(read_frame(&mut offer).await?)?;
        let session = profile.session(&doc)?;
        let binding = session.binding();
        let wire = session.pack(&payload)?;
        let mut stream = control.open_stream(peer, protocol).await?;
        write_frame(&mut stream, binding.as_bytes()).await?;
        write_frame(&mut stream, wire.as_bytes()).await?;
        if read_frame(&mut stream).await? != b"validated" {
            return Err("record not validated".into());
        }
        write_frame(&mut stream, b"done").await?;
        eprintln!("validated by {peer} using {binding}");
        Ok::<(), Box<dyn Error + Send + Sync>>(())
    };
    tokio::pin!(send);
    loop {
        tokio::select! {result=&mut send=>{result?;break},_=swarm.select_next_some()=>{}}
    }
    loop {
        if let SwarmEvent::ConnectionClosed { peer_id, .. } = swarm.select_next_some().await {
            if peer_id == peer {
                return Ok(());
            }
        }
    }
}
