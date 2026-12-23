# Private network connectivity

The optional Cargo feature `relay` adds Circuit Relay v2 and AutoNAT v2 to the Rust transport. The default CLI and the ordinary P2P builder do not run either service. No public relay list is bundled.

## Run the isolated lab

From the repository root, run `bash tools/relay-lab.sh` on Linux with Docker, Rust, GNU timeout and strip. The script builds an ephemeral image and starts four unprivileged containers on two internal bridge networks. It publishes no host ports and removes its resources on exit.

```text
network A                         network B
provider ---- hub / relay -------- fallback client
   |
direct client
```

1. The provider reserves a circuit and advertises a test address. AutoNAT verifies that the hub can dial its TCP listener. This says nothing about reachability from network B.
2. The direct client on A pins the provider identity, establishes a direct connection and validates its capability document.
3. The client on B has no direct route. It tries the pinned relay, validates the same provider's offer, drops the connection, then repeats with the same client identity. The expected result is one direct path and two relayed paths. Depending on platform routing, the direct failure can be Unreachable or Timeout.

Each container has a 128 MiB memory limit and a 32 process limit. The lab hub allows four reservations, one per peer, and four active circuits, two per peer. Each circuit is limited to 30 seconds and 256 KiB. The hub only exists for this test. Do not expose it to other networks.

## Host integration

See [the executable example](examples/relay_lab.rs) and [the client API](src/connectivity.rs).

- Call connectivity::connect with your persistent identity, a pinned destination PeerId, a direct address without a peer suffix, an optional pair containing the relay address ending in its PeerId and a separately trusted relay ID, and two dial deadlines. Use None to prohibit fallback. Validate the network addresses against your egress policy before dialing.
- Inspect Session.path or the returned pair of direct and optional relay failures. Only a transport failure or timeout permits fallback. An explicit peer identity mismatch stops immediately. A fresh swarm per attempt prevents a late dial from completing on the wrong path. Keep polling the returned swarm. Recheck authorization before every application operation.
- For inbound reservations, use connectivity::build and listen on the address from reservation. Enable AutoNAT only on trusted networks. Enabling it also enables Identify, which shares protocol and network metadata. The lab feeds the local listener to the probe explicitly. Evaluate the exact tested address and server identity before changing reachability policy.
- Dial deadlines precede application traffic. Do not automatically retry a submitted operation when a connection drops. Reconcile its receipt first. Bound simultaneous sessions at the host level because connection limits are per swarm.

The lab tests isolated bridges on one machine. Carrier NAT, geographically separate hosts, address churn and long-lived reservation renewal require separate deployment tests.

## Two independent NAT gateways on Linux

Run `bash tools/nat-lab.sh` as an ordinary user with unprivileged user and
network namespaces, util-linux, procps, iproute2, nftables and kernel NAT
support. The script fails if isolation is unavailable. It creates no host
interfaces, routes or firewall rules. All five namespaces are temporary.

```text
provider -- NAT A -- relay / AutoNAT server -- NAT B -- client
10.1.0.2    192.0.1.2                  192.0.2.2      10.2.0.2
```

The relay also routes between the two WAN segments. Each gateway translates
outbound connections and refuses inbound TCP on 4041. The provider requests
an AutoNAT check of its gateway address. Before the client starts, the lab
requires both a failed probe and a matching firewall counter. The client
then attempts direct access twice with a fresh swarm each time, retains its
identity and verifies the provider capability document over each fallback
circuit. Both NAT counters must show actual translation. The same circuit
limits as the bridge lab apply, with a 75 second overall network deadline.

This checks reconnection after controlled disconnects. It does not simulate
a relay crash, test carrier equipment or establish availability across
physical sites. An unsuccessful probe alone cannot identify the cause of
an inbound failure outside this controlled setup.
