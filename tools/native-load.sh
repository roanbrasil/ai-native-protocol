#!/usr/bin/env bash
# Linux lab. Network changes exist only inside the temporary network namespace.
set -euo pipefail
cd "$(dirname "$0")/.."
peer=$(realpath "$1")
client=$(realpath "$2")
test -x "$peer" && test -x "$client"
summary=${GITHUB_STEP_SUMMARY:-/dev/stdout}
echo "### $(uname -m) transport echo" >> "$summary"
for mode in baseline impaired; do
  echo "#### $mode" >> "$summary"
  echo '~~~text' >> "$summary"
  # Never run fixture binaries with privileges. Fail if the network cannot be isolated.
  sudo -n unshare --net -- /bin/bash -eu -c '
    ip link set lo up
    if [ "$1" = impaired ]; then
      tc qdisc add dev lo root netem delay 1ms loss 0.05%
      tc qdisc show dev lo
    fi
    runuser -u "$2" -- env ANP_ROUNDS=2000 timeout 300 python3 interop/check.py "$3" "$4"
    if [ "$1" = impaired ]; then tc -s qdisc show dev lo; fi
  ' lab "$mode" "$(id -un)" "$peer" "$client" | tee -a "$summary"
  echo '~~~' >> "$summary"
done
