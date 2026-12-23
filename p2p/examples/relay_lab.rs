//! Disposable private-network test fixture. Never expose its relay to untrusted peers.
use ai_native_p2p::{
    connectivity::{self, ClientEvent},
    write_frame, Options, PeerId, CAPABILITIES,
};
use ai_native_protocol::Profile;
use futures::StreamExt;
use libp2p::{
    autonat::v2,
    identity::Keypair,
    multiaddr::Protocol,
    noise, relay,
    swarm::{FromSwarm, NetworkBehaviour, NewExternalAddrCandidate, SwarmEvent},
    tcp, yamux, Multiaddr, SwarmBuilder,
};
use std::time::Duration;

#[derive(NetworkBehaviour)]
struct Hub {
    relay: relay::Behaviour,
    probe: v2::server::Behaviour,
    identify: libp2p::identify::Behaviour,
}

async fn hub() {
    let config = relay::Config {
        max_reservations: 4,
        max_reservations_per_peer: 1,
        max_circuits: 4,
        max_circuits_per_peer: 2,
        max_circuit_duration: Duration::from_secs(30),
        max_circuit_bytes: 262144,
        ..Default::default()
    };
    let mut s = SwarmBuilder::with_new_identity()
        .with_tokio()
        .with_tcp(
            tcp::Config::default(),
            noise::Config::new,
            yamux::Config::default,
        )
        .unwrap()
        .with_behaviour(|key| Hub {
            relay: relay::Behaviour::new(key.public().to_peer_id(), config),
            probe: Default::default(),
            identify: libp2p::identify::Behaviour::new(libp2p::identify::Config::new(
                "/ai-native/0.1".into(),
                key.public(),
            )),
        })
        .unwrap()
        .build();
    s.listen_on("/ip4/0.0.0.0/tcp/4040".parse().unwrap())
        .unwrap();
    loop {
        if let SwarmEvent::NewListenAddr { address, .. } = s.select_next_some().await {
            s.add_external_address(address);
            println!("hub {}", s.local_peer_id());
        }
    }
}

async fn provider(
    relay_addr: Multiaddr,
    hub: PeerId,
    local: Multiaddr,
    external: Option<Multiaddr>,
) {
    let mut s = connectivity::build(Keypair::generate_ed25519(), Options::default(), true).unwrap();
    let mut incoming = s
        .behaviour()
        .network
        .channels
        .new_control()
        .accept(CAPABILITIES)
        .unwrap();
    s.listen_on(local.clone()).unwrap();
    s.listen_on(connectivity::reservation(relay_addr, hub).unwrap())
        .unwrap();
    let mut tested = false;
    let mut reserved = false;
    let peer = *s.local_peer_id();
    let respond = async move {
        while let Some((_, mut stream)) = incoming.next().await {
            let doc = Profile::aap().unwrap().describe().to_string();
            tokio::time::timeout(
                Duration::from_secs(3),
                write_frame(&mut stream, doc.as_bytes()),
            )
            .await
            .unwrap()
            .unwrap();
        }
    };
    tokio::pin!(respond);
    loop {
        let event = tokio::select! {
            _=&mut respond=>panic!("accept closed"),
            event=s.select_next_some()=>event
        };
        match event {
            SwarmEvent::NewListenAddr { address, .. }
                if address.iter().any(|p| matches!(p, Protocol::Tcp(4041)))
                    && !address.to_string().contains("127.0.0.1") =>
            {
                s.behaviour_mut()
                    .reachability
                    .as_mut()
                    .unwrap()
                    .on_swarm_event(FromSwarm::NewExternalAddrCandidate(
                        NewExternalAddrCandidate {
                            addr: external.as_ref().unwrap_or(&address),
                        },
                    ));
            }
            SwarmEvent::NewListenAddr { address, .. }
                if address.iter().any(|v| v == Protocol::P2pCircuit) =>
            {
                reserved = true
            }
            SwarmEvent::Behaviour(ClientEvent::Reachability(report)) => {
                assert_eq!(report.server, hub);

                if !matches!(report.tested_addr.iter().nth(1), Some(Protocol::Tcp(4041))) {
                    continue;
                }
                if let Some(candidate) = &external {
                    if report.tested_addr != *candidate {
                        continue;
                    }
                    assert!(report.result.is_err());
                    println!("autonat inbound_failed");
                } else {
                    assert!(report.result.is_ok());
                    println!("autonat reachable_from_hub");
                }
                tested = true;
            }
            SwarmEvent::ListenerClosed { .. } => panic!("listener closed"),
            _ => {}
        }
        if tested && reserved {
            println!("provider {peer}");
            tested = false;
        }
    }
}

async fn request(
    mut s: libp2p::Swarm<connectivity::Client>,
    target: PeerId,
) -> Result<(), &'static str> {
    let mut control = s.behaviour().network.channels.new_control();
    let read = ai_native_p2p::capability::live_offer(&mut control, target, Duration::from_secs(4));
    tokio::pin!(read);
    loop {
        tokio::select! {
        result=&mut read=>{
        let doc=result.map_err(|_|"offer_failed")?;
        Profile::aap().unwrap().select_peer(&doc).map_err(|_|"incompatible")?;
        return Ok(())
        }
        _=s.select_next_some()=>{}
        }
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let a: Vec<_> = std::env::args().collect();
    if a[1] == "hub" {
        return hub().await;
    }
    let relay_addr: Multiaddr = a[2].parse().unwrap();
    let hub = a[3].parse().unwrap();
    let direct: Multiaddr = a[4].parse().unwrap();
    if a[1] == "provider" {
        return provider(
            relay_addr,
            hub,
            direct,
            a.get(5).map(|v| v.parse().unwrap()),
        )
        .await;
    }
    let target = a[5].parse().unwrap();
    let key = Keypair::generate_ed25519();
    let fallback = a[1] == "fallback";
    for attempt in 1..=if fallback { 2 } else { 1 } {
        let session = connectivity::connect(
            key.clone(),
            Options::default(),
            target,
            direct.clone(),
            Some((relay_addr.clone(), hub)),
            [Duration::from_secs(2), Duration::from_secs(8)],
        )
        .await
        .unwrap();
        assert_eq!(session.swarm.local_peer_id(), &key.public().to_peer_id());
        assert_eq!(
            matches!(session.path, connectivity::Path::Relayed { .. }),
            fallback
        );
        println!("path={:?} attempt={attempt}", session.path);
        request(session.swarm, target).await.unwrap();
    }
}
