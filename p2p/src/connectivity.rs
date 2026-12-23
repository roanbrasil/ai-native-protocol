//! Explicit relay client. The host polls the swarm and selects trusted relay addresses.
use crate::{Network, Options, PeerId};
use libp2p::{
    autonat::v2,
    identity,
    multiaddr::Protocol,
    noise, relay,
    swarm::{behaviour::toggle::Toggle, NetworkBehaviour},
    tcp, yamux, Multiaddr, Swarm, SwarmBuilder,
};
use std::{error::Error, time::Duration};

#[derive(NetworkBehaviour)]
pub struct Client {
    pub network: Network,
    pub relay: relay::client::Behaviour,
    pub reachability: Toggle<v2::client::Behaviour>,
    pub identify: Toggle<libp2p::identify::Behaviour>,
}

pub fn build(
    key: identity::Keypair,
    options: Options,
    autonat: bool,
) -> Result<Swarm<Client>, Box<dyn Error + Send + Sync>> {
    let network = crate::network(&key, options, false)?;
    Ok(SwarmBuilder::with_existing_identity(key)
        .with_tokio()
        .with_tcp(
            tcp::Config::default().nodelay(true),
            noise::Config::new,
            yamux::Config::default,
        )?
        .with_quic()
        .with_relay_client(noise::Config::new, yamux::Config::default)?
        .with_behaviour(move |key, relay| Client {
            network,
            relay,
            reachability: autonat.then(v2::client::Behaviour::default).into(),
            identify: autonat
                .then(|| {
                    libp2p::identify::Behaviour::new(libp2p::identify::Config::new(
                        "/ai-native/0.1".into(),
                        key.public(),
                    ))
                })
                .into(),
        })?
        .with_swarm_config(|cfg| cfg.with_idle_connection_timeout(Duration::from_secs(60)))
        .build())
}

/// Only a direct transport ending in the configured relay identity is eligible.
pub fn reservation(mut addr: Multiaddr, pinned: PeerId) -> Option<Multiaddr> {
    if addr.pop() != Some(Protocol::P2p(pinned))
        || addr.is_empty()
        || addr
            .iter()
            .any(|p| matches!(p, Protocol::P2pCircuit | Protocol::P2p(_)))
    {
        return None;
    }
    Some(addr.with(Protocol::P2p(pinned)).with(Protocol::P2pCircuit))
}

#[test]
fn require_pinned_single_hop() {
    let id = PeerId::random();
    let a: Multiaddr = "/ip4/127.0.0.1/tcp/5432".parse().unwrap();
    assert!(reservation(a.clone(), id).is_none());
    let a = a.with(Protocol::P2p(id));
    assert!(reservation(a.clone(), PeerId::random()).is_none());
    let circuit = reservation(a, id).unwrap();
    assert!(reservation(circuit.with(Protocol::P2p(id)), id).is_none());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    InvalidRoute,
    Setup,
    Rejected,
    Unreachable,
    Timeout,
    IdentityMismatch,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    Direct,
    Relayed { direct_failure: Failure },
}

pub struct Session {
    pub swarm: Swarm<Client>,
    pub path: Path,
}

async fn attempt(
    key: identity::Keypair,
    options: Options,
    addr: Multiaddr,
    target: PeerId,
    relayed: bool,
) -> Result<Swarm<Client>, Failure> {
    use futures::StreamExt;
    use libp2p::swarm::{DialError, SwarmEvent};
    let mut swarm = build(key, options, false).map_err(|_| Failure::Setup)?;
    swarm
        .dial(addr.with(Protocol::P2p(target)))
        .map_err(|_| Failure::Rejected)?;
    loop {
        match swarm.select_next_some().await {
            SwarmEvent::ConnectionEstablished {
                peer_id, endpoint, ..
            } if peer_id == target => {
                if endpoint.is_relayed() != relayed {
                    return Err(Failure::InvalidRoute);
                }
                return Ok(swarm);
            }
            SwarmEvent::OutgoingConnectionError { error, .. } => {
                return Err(match error {
                    DialError::WrongPeerId { .. } => Failure::IdentityMismatch,
                    DialError::Transport(_) => Failure::Unreachable,
                    _ => Failure::Rejected,
                })
            }
            _ => {}
        }
    }
}

/// Dial once per route before any application operation. Callers must poll the returned swarm.
/// Only explicitly configured relay addresses are allowed. The two timeouts are independent.
pub async fn connect(
    key: identity::Keypair,
    options: Options,
    target: PeerId,
    direct: Multiaddr,
    relay: Option<(Multiaddr, PeerId)>,
    timeouts: [Duration; 2],
) -> Result<Session, (Failure, Option<Failure>)> {
    if direct.is_empty()
        || direct
            .iter()
            .any(|p| matches!(p, Protocol::P2p(_) | Protocol::P2pCircuit))
        || target == key.public().to_peer_id()
    {
        return Err((Failure::InvalidRoute, None));
    }
    let direct_failure = match tokio::time::timeout(
        timeouts[0],
        attempt(key.clone(), options, direct, target, false),
    )
    .await
    {
        Ok(Ok(swarm)) => {
            return Ok(Session {
                swarm,
                path: Path::Direct,
            })
        }
        Ok(Err(Failure::Unreachable)) => Failure::Unreachable,
        Ok(Err(e)) => return Err((e, None)),
        Err(_) => Failure::Timeout,
    };
    let (addr, pin) = relay.ok_or((direct_failure, None))?;
    if pin == target || pin == key.public().to_peer_id() {
        return Err((direct_failure, Some(Failure::InvalidRoute)));
    }
    let route = reservation(addr, pin).ok_or((direct_failure, Some(Failure::InvalidRoute)))?;
    let swarm = tokio::time::timeout(timeouts[1], attempt(key, options, route, target, true))
        .await
        .unwrap_or(Err(Failure::Timeout))
        .map_err(|e| (direct_failure, Some(e)))?;
    Ok(Session {
        swarm,
        path: Path::Relayed { direct_failure },
    })
}

#[tokio::test]
async fn identity_failure_does_not_try_the_relay() {
    use futures::StreamExt;
    use libp2p::swarm::SwarmEvent;
    let mut listener =
        crate::build(identity::Keypair::generate_ed25519(), Options::default()).unwrap();
    listener
        .listen_on("/ip4/127.0.0.1/tcp/0".parse().unwrap())
        .unwrap();
    let direct = loop {
        if let SwarmEvent::NewListenAddr { address, .. } = listener.select_next_some().await {
            break address;
        }
    };
    // A deliberately invalid relay would produce a secondary error if fallback ran.
    let lookup = connect(
        identity::Keypair::generate_ed25519(),
        Options::default(),
        PeerId::random(),
        direct.clone(),
        Some((direct, PeerId::random())),
        [Duration::from_secs(4); 2],
    );
    tokio::pin!(lookup);
    loop {
        tokio::select! {
            _=listener.select_next_some()=>{},
            outcome=&mut lookup=>{
                assert_eq!(outcome.err(),Some((Failure::IdentityMismatch,None)));
                break;
            }
        }
    }
}
