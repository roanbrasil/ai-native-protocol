use ai_native_p2p::{build, Options, StreamProtocol, CAPABILITIES, DECISIONS};
use ai_native_p2p::{read_frame, write_frame};
use ai_native_protocol::Profile;
use futures::{AsyncReadExt, AsyncWriteExt, StreamExt};
use libp2p::{identity::Keypair, swarm::SwarmEvent};
use std::time::Duration;

async fn exchange(address: &str) {
    let mut server = build(
        Keypair::generate_ed25519(),
        Options {
            gossip: true,
            discovery: true,
        },
    )
    .unwrap();
    let mut client = build(Keypair::generate_ed25519(), Options::default()).unwrap();
    let peer = *server.local_peer_id();
    let sender = *client.local_peer_id();
    let mut incoming = server.behaviour().channels.new_control();
    #[cfg(feature = "evidence")]
    let mut evidence = incoming.accept(ai_native_p2p::evidence::SNAPSHOT).unwrap();
    const STATUS: StreamProtocol = StreamProtocol::new("/example.org/job-status/1");
    let mut status = incoming.accept(STATUS).unwrap();
    let mut caps = incoming.accept(CAPABILITIES).unwrap();
    let mut decisions = incoming.accept(DECISIONS).unwrap();
    assert!(incoming.accept(DECISIONS).is_err());
    let mut control = client.behaviour().channels.new_control();
    server.listen_on(address.parse().unwrap()).unwrap();
    let addr = loop {
        if let SwarmEvent::NewListenAddr { address, .. } = server.select_next_some().await {
            break address;
        }
    };
    client
        .dial(addr.with(libp2p::multiaddr::Protocol::P2p(peer)))
        .unwrap();
    let mut connections = 0;
    let mut established = false;
    while !established {
        tokio::select! {
            _=server.select_next_some()=>{},
            event=client.select_next_some()=>if let SwarmEvent::ConnectionEstablished{peer_id,..}=event {
                assert_eq!(peer_id,peer);
                connections+=1;
                established=true;
            }
        }
    }
    let work = async {
        use ai_native_p2p::admission::{Admission, Lane};
        let admission = Admission::default();
        let _full = admission
            .reserve(sender, Lane::Bulk, 16 * 1024 * 1024)
            .unwrap();
        assert!(admission.reserve(sender, Lane::Bulk, 1).is_err());
        let _offer_slot = admission.reserve(sender, Lane::Control, 65536).unwrap();
        let _decision_slot = admission.reserve(sender, Lane::Tokens, 131072).unwrap();
        let mut c = control.clone();
        let (a, b) = tokio::join!(
            control.open_stream(peer, CAPABILITIES),
            c.open_stream(peer, DECISIONS)
        );
        let (mut offer, mut send) = (a.unwrap(), b.unwrap());
        let (source, mut reply) = caps.next().await.unwrap();
        assert_eq!(source, sender);
        let (source, mut recv) = decisions.next().await.unwrap();
        assert_eq!(source, sender);
        let policy = ai_native_p2p::access::Policy::default();
        policy.replace([(sender, STATUS)]).unwrap();
        let mut probe = control.open_stream(peer, STATUS).await.unwrap();
        let (caller, mut handler) = status.next().await.unwrap();
        let grant = policy.authorize(caller, STATUS).unwrap();
        grant.check().unwrap();
        write_frame(&mut probe, b"job-42").await.unwrap();
        assert_eq!(read_frame(&mut handler).await.unwrap(), b"job-42");
        grant.check().unwrap();
        write_frame(&mut handler, b"pending").await.unwrap();
        assert_eq!(read_frame(&mut probe).await.unwrap(), b"pending");
        policy.replace([]).unwrap();
        assert!(grant.check().is_err());
        let profile = Profile::aap().unwrap();
        let doc = profile.describe().to_string();
        write_frame(&mut reply, doc.as_bytes()).await.unwrap();
        let bytes = read_frame(&mut offer).await.unwrap();
        let remote = std::str::from_utf8(&bytes).unwrap();
        let payload = include_str!("../../examples/split.json");
        let wire = profile.pack_for(remote, payload).unwrap();
        let selected = profile.select_peer(remote).unwrap();
        let binding = selected["binding"].as_str().unwrap();
        assert!(control
            .open_stream(peer, StreamProtocol::new("/unknown/1"))
            .await
            .is_err());
        write_frame(&mut send, binding.as_bytes()).await.unwrap();
        write_frame(&mut send, wire.as_bytes()).await.unwrap();
        send.close().await.unwrap();
        assert_eq!(read_frame(&mut recv).await.unwrap(), binding.as_bytes());
        let body = String::from_utf8(read_frame(&mut recv).await.unwrap()).unwrap();
        assert_eq!(body, wire);
        assert!(profile
            .unpack(binding, &body)
            .unwrap()
            .contains("needs_review"));
        drop(_full);
        #[cfg(feature = "evidence")]
        {
            let _sync = admission
                .reserve(sender, Lane::Bulk, ai_native_evidence::MAX_BYTES)
                .unwrap();
            use ai_native_evidence::Journal;
            use ai_native_p2p::evidence::{pull, serve, SNAPSHOT};
            let mut left = Journal::default();
            let mut right = Journal::default();
            left.append(&sender.to_string(), payload).unwrap();
            right.append(&peer.to_string(), payload).unwrap();
            let mut outbound = control.open_stream(peer, SNAPSHOT).await.unwrap();
            let (remote, mut inbound) = evidence.next().await.unwrap();
            assert_eq!(remote, sender);
            let (a, b) = tokio::join!(serve(&mut outbound, &left), pull(&mut inbound, &mut right));
            a.unwrap();
            b.unwrap();
            let (a, b) = tokio::join!(serve(&mut inbound, &right), pull(&mut outbound, &mut left));
            a.unwrap();
            b.unwrap();
            assert_eq!(left.heads().count(), 2);
            let (a, b) = tokio::join!(serve(&mut outbound, &left), pull(&mut inbound, &mut right));
            assert_eq!(a.unwrap(), 2);
            b.unwrap();
            assert_eq!(left.checkpoint(), right.checkpoint());
        }
        reply.write_all(b"ok").await.unwrap();
        reply.flush().await.unwrap();
        let mut ack = [0; 2];
        offer.read_exact(&mut ack).await.unwrap();
        assert_eq!(&ack, b"ok");
    };
    tokio::pin!(work);
    loop {
        tokio::select! {
            _=&mut work=>break,
            _=server.select_next_some()=>{},
            event=client.select_next_some()=>if matches!(event,SwarmEvent::ConnectionEstablished{..}) {connections+=1}
        }
    }
    assert_eq!(connections, 1);
}

#[tokio::test]
async fn one_tcp_yamux_connection() {
    tokio::time::timeout(Duration::from_secs(15), exchange("/ip4/127.0.0.1/tcp/0"))
        .await
        .unwrap();
}
#[tokio::test]
async fn one_quic_connection() {
    tokio::time::timeout(
        Duration::from_secs(15),
        exchange("/ip4/127.0.0.1/udp/0/quic-v1"),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn signed_notice_and_dht_lookup() {
    use ai_native_p2p::NetworkEvent;
    use libp2p::{gossipsub, kad};
    tokio::time::timeout(Duration::from_secs(15),async {
        let options = Options{gossip:true,discovery:true};
        let mut a=build(Keypair::generate_ed25519(),options).unwrap();
        let mut b=build(Keypair::generate_ed25519(),options).unwrap();
        let sender=*a.local_peer_id();
        let receiver=*b.local_peer_id();
        use ai_native_p2p::capability::{TOPIC,Notices,notice,capability_key};
        let topic=gossipsub::IdentTopic::new(TOPIC);
        let k=capability_key("ayllu/aap/0.1","debate.decision").unwrap();
        b.behaviour_mut().gossip.as_mut().unwrap().subscribe(&topic).unwrap();
        b.behaviour_mut().discovery.as_mut().unwrap().set_mode(Some(kad::Mode::Server));
        b.listen_on("/ip4/127.0.0.1/udp/0/quic-v1".parse().unwrap()).unwrap();
        let address=loop {
            if let SwarmEvent::NewListenAddr{address,..}=b.select_next_some().await {break address}
        };
        let dht=a.behaviour_mut().discovery.as_mut().unwrap();
        dht.add_address(&receiver,address);
        let lookup=dht.get_closest_peers(receiver);
        let (mut received,mut resolved)=(false,false);
        while !(received && resolved) {
            tokio::select! {
                e=a.select_next_some()=>match e {
                    SwarmEvent::Behaviour(NetworkEvent::Gossip(gossipsub::Event::Subscribed{peer_id,..})) if peer_id==receiver=>{
                        a.behaviour_mut().gossip.as_mut().unwrap().publish(topic.clone(),notice(&k,110)).unwrap();
                    },
                    SwarmEvent::Behaviour(NetworkEvent::Discovery(kad::Event::OutboundQueryProgressed{id,result:kad::QueryResult::GetClosestPeers(Ok(result)),..})) if id==lookup=>{
                        resolved=result.peers.iter().any(|p|p.peer_id==receiver);
                    },
                    _=>{}
                },
                e=b.select_next_some()=>if let SwarmEvent::Behaviour(NetworkEvent::Gossip(gossipsub::Event::Message{message,..}))=e {
                    assert_eq!(message.source,Some(sender));
                    let mut registry=ai_native_p2p::capability::ProviderRegistry::new(Profile::aap().unwrap(),[sender].into()).unwrap();
                    assert_eq!(registry.observe(&message,100),Some(sender));
                    assert_eq!(registry.observe(&message,100),None);
                    assert!(registry.session(&sender).is_none());
                    let mut cache=Notices::default();
                    assert_eq!(cache.observe(&message,&k,100),Some(sender));
                    assert_eq!(cache.observe(&message,&k,100),None);
                    assert_eq!(Notices::default().observe(&message,&k,110),None);
                    received=true;
                }
            }
        }
    }).await.unwrap();
}

#[tokio::test]
async fn discover_provider_through_a_seed() {
    use ai_native_p2p::{capability::capability_key, Network, NetworkEvent};
    use libp2p::{kad, Multiaddr, Swarm};
    async fn listen(node: &mut Swarm<Network>) -> Multiaddr {
        node.listen_on("/ip4/127.0.0.1/udp/0/quic-v1".parse().unwrap())
            .unwrap();
        loop {
            if let SwarmEvent::NewListenAddr { address, .. } = node.select_next_some().await {
                node.add_external_address(address.clone());
                return address;
            }
        }
    }
    tokio::time::timeout(Duration::from_secs(20), async {
        let make = || build(Keypair::generate_ed25519(), Options{ discovery:true, gossip:false }).unwrap();
        let (mut seed,mut agent,mut client)=(make(),make(),make());
        seed.behaviour_mut().discovery.as_mut().unwrap().set_mode(Some(kad::Mode::Server));
        let seed_addr=listen(&mut seed).await;
        listen(&mut agent).await;
        let provider=*agent.local_peer_id();
        let doc=Profile::aap().unwrap().describe();
        let key=capability_key(doc["profile"].as_str().unwrap(),doc["operation"].as_str().unwrap()).unwrap();
        for node in [&mut agent,&mut client] {
            node.behaviour_mut().discovery.as_mut().unwrap().add_address(seed.local_peer_id(),seed_addr.clone());
        }
        let publish=agent.behaviour_mut().discovery.as_mut().unwrap().start_providing(key.clone()).unwrap();
        let mut registry=ai_native_p2p::capability::ProviderRegistry::new(Profile::aap().unwrap(),[provider].into()).unwrap();
        assert_eq!(registry.key(),&key);
        let mut lookup=None;
        loop {
            tokio::select! {
                _=seed.select_next_some()=>{},
                event=agent.select_next_some()=>if let SwarmEvent::Behaviour(NetworkEvent::Discovery(kad::Event::OutboundQueryProgressed{id,result:kad::QueryResult::StartProviding(Ok(_)),..}))=event {
                    if id==publish {lookup=Some(client.behaviour_mut().discovery.as_mut().unwrap().get_providers(key.clone()));}
                },
                event=client.select_next_some()=>if let SwarmEvent::Behaviour(NetworkEvent::Discovery(kad::Event::OutboundQueryProgressed{id,result:kad::QueryResult::GetProviders(Ok(kad::GetProvidersOk::FoundProviders{providers,key})),..}))=event {
                    if Some(id)==lookup && registry.candidates(&key,&providers)==[provider] {break;}
                }
            }
        }

        let mut inbound=agent.behaviour().channels.new_control().accept(CAPABILITIES).unwrap();
        let mut control=client.behaviour().channels.new_control();
        {
        let check=async{
            let reply=async{
                let (_,mut stream)=inbound.next().await.unwrap();
                write_frame(&mut stream,doc.to_string().as_bytes()).await.unwrap();
            };
            let (offer,())=tokio::join!(registry.refresh(&mut control,provider,Duration::from_secs(5)),reply);
            offer.unwrap();
            assert!(registry.session(&provider).is_some());
            let incompatible=async{
                let (_,mut stream)=inbound.next().await.unwrap();
                let bad=doc.to_string().replace("debate.decision","other");
                write_frame(&mut stream,bad.as_bytes()).await.unwrap();
            };
            let (bad,())=tokio::join!(registry.refresh(&mut control,provider,Duration::from_secs(5)),incompatible);
            assert_eq!(bad.unwrap_err().kind(),std::io::ErrorKind::InvalidData);
            assert!(registry.session(&provider).is_none());
        };
        tokio::pin!(check);
        loop{tokio::select!{_=seed.select_next_some()=>{},_=client.select_next_some()=>{},_=agent.select_next_some()=>{},_= &mut check=>break}}
        }
        agent.behaviour_mut().discovery.as_mut().unwrap().stop_providing(&key);
        let mut control=client.behaviour().channels.new_control();
        {
        let stale=registry.refresh(&mut control,provider,Duration::from_millis(100));
        tokio::pin!(stale);
        loop{tokio::select!{_=client.select_next_some()=>{},_=agent.select_next_some()=>{},result=&mut stale=>{assert_eq!(result.unwrap_err().kind(),std::io::ErrorKind::TimedOut);break;}}}
        }
        assert!(registry.session(&provider).is_none());
        registry.revoke(&provider);
        assert_eq!(registry.refresh(&mut control,provider,Duration::from_secs(1)).await.unwrap_err().kind(),std::io::ErrorKind::PermissionDenied);
    }).await.unwrap();
}
