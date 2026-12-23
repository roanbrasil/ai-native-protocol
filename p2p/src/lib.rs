//! Optional asynchronous transport. Applications own and poll the swarm.
pub mod binary;
pub mod capability;
#[cfg(feature = "relay")]
pub mod connectivity;
#[cfg(feature = "evidence")]
pub mod evidence;
use libp2p::{
    gossipsub, identity, kad, noise,
    swarm::{behaviour::toggle::Toggle, NetworkBehaviour},
    tcp, yamux, Swarm, SwarmBuilder,
};
pub use libp2p::{PeerId, StreamProtocol};
pub use libp2p_stream::{Control, IncomingStreams};
use std::{error::Error, time::Duration};

pub const CAPABILITIES: StreamProtocol = StreamProtocol::new("/ai-native/capabilities/0.1");
pub const LIVE_RUNS: StreamProtocol = StreamProtocol::new("/ai-native/live/0.1");
pub const SERVICE_OFFERS: StreamProtocol = StreamProtocol::new("/ai-native/offer/0.1");
pub const DECISIONS: StreamProtocol = StreamProtocol::new("/ai-native/decision/0.1");

#[derive(Default, Clone, Copy)]
pub struct Options {
    pub gossip: bool,
    pub discovery: bool,
}

// The derive emits unreachable conversions for the stream handler's Infallible output.
#[allow(unreachable_code)]
mod behaviour {
    use super::*;
    #[derive(NetworkBehaviour)]
    pub struct Network {
        pub limits: libp2p::connection_limits::Behaviour,
        pub lan: Toggle<libp2p::mdns::tokio::Behaviour>,
        pub gossip: Toggle<gossipsub::Behaviour>,
        pub discovery: Toggle<kad::Behaviour<kad::store::MemoryStore>>,
        pub channels: libp2p_stream::Behaviour,
    }
}
pub use behaviour::{Network, NetworkEvent};

/// Supply a stable key for persistent identities. This never listens or dials automatically.
pub fn build(
    key: identity::Keypair,
    options: Options,
) -> Result<Swarm<Network>, Box<dyn Error + Send + Sync>> {
    build_with_lan(key, options, false)
}

pub fn build_with_lan(
    key: identity::Keypair,
    options: Options,
    enable_mdns: bool,
) -> Result<Swarm<Network>, Box<dyn Error + Send + Sync>> {
    let network = network(&key, options, enable_mdns)?;
    Ok(SwarmBuilder::with_existing_identity(key)
        .with_tokio()
        .with_tcp(
            tcp::Config::default().nodelay(true),
            noise::Config::new,
            yamux::Config::default,
        )?
        .with_quic()
        .with_behaviour(|_| network)?
        .with_swarm_config(|cfg| cfg.with_idle_connection_timeout(Duration::from_secs(60)))
        .build())
}

fn network(
    key: &identity::Keypair,
    options: Options,
    enable_mdns: bool,
) -> Result<Network, Box<dyn Error + Send + Sync>> {
    let peer = key.public().to_peer_id();
    let gossip = if options.gossip {
        Some(gossipsub::Behaviour::new(
            gossipsub::MessageAuthenticity::Signed(key.clone()),
            gossipsub::Config::default(),
        )?)
    } else {
        None
    };
    let discovery = options
        .discovery
        .then(|| kad::Behaviour::new(peer, kad::store::MemoryStore::new(peer)));
    let network = Network {
        limits: libp2p::connection_limits::Behaviour::new(
            libp2p::connection_limits::ConnectionLimits::default()
                .with_max_established(Some(128))
                .with_max_established_per_peer(Some(2))
                .with_max_pending_incoming(Some(32))
                .with_max_pending_outgoing(Some(32)),
        ),
        lan: enable_mdns
            .then(|| libp2p::mdns::tokio::Behaviour::new(Default::default(), peer))
            .transpose()?
            .into(),
        channels: libp2p_stream::Behaviour::new(),
        gossip: gossip.into(),
        discovery: discovery.into(),
    };
    Ok(network)
}

use futures::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use std::io;

/// Ceiling for each transport frame. Profile-specific payload limits still apply.
pub const MAX_FRAME: usize = 65536;

fn checked_length(n: usize) -> io::Result<usize> {
    if n > MAX_FRAME {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame exceeds 64 KiB",
        ))
    } else {
        Ok(n)
    }
}

/// Write one length-prefixed frame. Drop the stream after a cancelled operation.
pub async fn write_frame<W: AsyncWrite + Unpin>(stream: &mut W, data: &[u8]) -> io::Result<()> {
    let n = checked_length(data.len())? as u32;
    stream.write_all(&n.to_be_bytes()).await?;
    stream.write_all(data).await?;
    stream.flush().await
}

/// Validate the length before allocating a buffer.
pub async fn read_frame<R: AsyncRead + Unpin>(stream: &mut R) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    let mut data = vec![0; checked_length(u32::from_be_bytes(header) as usize)?];
    stream.read_exact(&mut data).await?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn framing() -> io::Result<()> {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, b"first").await?;
        write_frame(&mut bytes, b"second").await?;
        let mut reader = &bytes[..];
        assert_eq!(read_frame(&mut reader).await?, b"first");
        assert_eq!(read_frame(&mut reader).await?, b"second");
        assert!(read_frame(&mut &[0, 0, 0, 2, 1][..]).await.is_err());
        assert!(read_frame(&mut &[255; 4][..]).await.is_err());
        assert!(write_frame(&mut bytes, &vec![0; MAX_FRAME + 1])
            .await
            .is_err());
        Ok(())
    }
}

pub mod access;
pub mod admission;
pub mod ranking;
pub mod scheduler;
#[cfg(feature = "evidence")]
pub mod witness;
