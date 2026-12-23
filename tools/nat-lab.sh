#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -j4 --manifest-path p2p/Cargo.toml --all-features --example relay_lab
lab=$(realpath "${CARGO_TARGET_DIR:-p2p/target}/debug/examples/relay_lab")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Every network change runs inside a disposable, disconnected namespace.
timeout 75 unshare -Urn -- bash -euo pipefail -s "$lab" "$tmp" <<'INNER'
lab=$1
tmp=$2
trap 'jobs -pr | xargs -r kill; wait || true' EXIT
ip link set lo up
spawn(){
  unshare -n bash -ec 'ip link set lo up; touch "$1"; exec sleep 80' _ "$tmp/$1" &
  pid=$!
  until test -f "$tmp/$1"; do kill -0 "$pid"; sleep .05; done
}
for side in 1 2; do
  spawn "gw$side"
  gw=$pid
  spawn "peer$side"
  peer[$side]=$pid
  router=(nsenter -t "$gw" -n)
  host=(nsenter -t "$pid" -n)
  ip link add "hub$side" type veth peer name wan netns "$gw"
  ip addr add "192.0.$side.1/24" dev "hub$side"
  ip link set "hub$side" up
  "${router[@]}" ip link add lan type veth peer name eth0 netns "$pid"
  "${router[@]}" ip addr add "192.0.$side.2/24" dev wan
  "${router[@]}" ip addr add "10.$side.0.1/24" dev lan
  "${router[@]}" ip link set wan up
  "${router[@]}" ip link set lan up
  "${router[@]}" ip route add default via "192.0.$side.1"
  "${router[@]}" sysctl -qw net.ipv4.ip_forward=1
  "${router[@]}" nft -f - <<'NFT'
table ip lab {
 chain outbound {
  type nat hook postrouting priority srcnat;
  oifname "wan" counter masquerade
 }
 chain inbound {
  type filter hook input priority filter;
  iifname "wan" tcp dport 4041 counter reject with tcp reset
 }
}
NFT
  "${host[@]}" ip addr add "10.$side.0.2/24" dev eth0
  "${host[@]}" ip link set eth0 up
  "${host[@]}" ip route add default via "10.$side.0.1"
  gateway[$side]=$gw
done
sysctl -qw net.ipv4.ip_forward=1
wait_id(){
 for _ in {1..150}; do
   if grep -q "^$1 " "$tmp/$1"; then awk -v key="$1" '$1==key {print $2;exit}' "$tmp/$1"; return; fi
   kill -0 "$2" || break
   sleep .15
 done
 cat "$tmp/$1" >&2
 return 1
}
"$lab" hub >"$tmp/hub" 2>&1 &
hub=$(wait_id hub "$!")
external=/ip4/192.0.1.2/tcp/4041
nsenter -t "${peer[1]}" -n "$lab" provider "/ip4/192.0.1.1/tcp/4040/p2p/$hub" "$hub" /ip4/0.0.0.0/tcp/4041 "$external" >"$tmp/provider" 2>&1 &
target=$(wait_id provider "$!")
grep '^autonat inbound_failed' "$tmp/provider"
nsenter -t "${gateway[1]}" -n nft list chain ip lab inbound | grep -E 'counter packets [1-9]'
nsenter -t "${peer[2]}" -n "$lab" fallback "/ip4/192.0.2.1/tcp/4040/p2p/$hub" "$hub" "$external" "$target"
for gw in "${gateway[@]}"; do
 nsenter -t "$gw" -n nft list chain ip lab outbound | grep -E 'counter packets [1-9]'
done
nsenter -t "${gateway[1]}" -n nft list chain ip lab inbound | grep -E 'counter packets [1-9]'
INNER
