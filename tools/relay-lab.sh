#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --manifest-path p2p/Cargo.toml --all-features --example relay_lab -j4
tmp=$(mktemp -d)
name="anp-$(basename "$tmp" | tr . - | tr A-Z a-z)"
image=debian@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
cleanup(){
  docker rm -f "$name-hub" "$name-provider" "$name-direct" "$name-fallback" >/dev/null 2>&1 || true
  docker network rm "$name-a" "$name-b" >/dev/null 2>&1 || true
  docker image rm "$name:lab" >/dev/null 2>&1 || true
  rm -rf "$tmp"
}
trap cleanup EXIT
strip -o "$tmp/lab" "${CARGO_TARGET_DIR:-p2p/target}/debug/examples/relay_lab"
chmod 555 "$tmp/lab"
printf "FROM %s\nCOPY --chmod=0555 lab /lab\n" "$image" > "$tmp/Dockerfile"
docker build --network none -t "$name:lab" "$tmp" >/dev/null
for net in a b; do docker network create --internal "$name-$net" >/dev/null; done
create(){
 local role=$1 net=$2
 shift 2
 docker create --name "$name-$role" --network "$name-$net" --cap-drop ALL --user 65532:65532 --read-only --memory=128m --pids-limit 32 "$name:lab" /lab "$role" "$@" >/dev/null
}
address(){
 docker inspect --format "{{(index .NetworkSettings.Networks \"$name-$2\").IPAddress}}" "$name-$1"
}
wait_id(){
 local id
 for _ in {1..80};do
   id=$(docker logs "$name-$1" 2>&1 | awk -v role="$1" '$1==role {print $2;exit}')
   if [[ -n "$id" ]];then echo "$id";return;fi
   if [[ $(docker inspect --format "{{.State.Running}}" "$name-$1") != true ]];then break;fi
   sleep 0.25
 done
 docker logs "$name-$1" >&2
 return 1
}
create hub a
docker network connect "$name-b" "$name-hub"
docker start "$name-hub" >/dev/null
hub=$(wait_id hub)
a="/ip4/$(address hub a)/tcp/4040/p2p/$hub"
b="/ip4/$(address hub b)/tcp/4040/p2p/$hub"
create provider a "$a" "$hub" /ip4/0.0.0.0/tcp/4041
docker start "$name-provider" >/dev/null
target=$(wait_id provider)
docker logs "$name-provider" |grep '^autonat '
direct="/ip4/$(address provider a)/tcp/4041"
create direct a "$a" "$hub" "$direct" "$target"
create fallback b "$b" "$hub" "$direct" "$target"
for role in direct fallback; do
 docker start "$name-$role" >/dev/null
 status=$(timeout 30 docker wait "$name-$role")
 docker logs "$name-$role"
 test "$status" = 0
done
