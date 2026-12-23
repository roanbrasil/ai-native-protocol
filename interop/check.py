"""Run against local fixtures only. Supply the Go executable and Rust example."""
import json
from pathlib import Path
import os
import socket
import subprocess
import sys

chunks = json.loads(Path(__file__).with_name("counting.json").read_text())
if not 2 <= len(chunks) <= 256:
    raise ValueError("invalid trace size")
trace = bytearray()
for chunk in chunks:
    raw = chunk.encode("ascii")
    if not 1 <= len(raw) <= 64:
        raise ValueError("invalid chunk size")
    trace.append(len(raw))
    trace.extend(raw)

with subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as peer:
    try:
        addresses = [peer.stdout.readline().strip() for _ in range(2)]
        tcp = next(a for a in addresses if "/tcp/" in a)
        quic = next(a for a in addresses if "/quic-v1/" in a)
        for addr in [tcp, quic]:
            subprocess.run([sys.argv[2], addr, "--replay"], input=trace, timeout=130, check=True)
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as silent:
            silent.bind(("127.0.0.1", 0))
            blocked = f"/ip4/127.0.0.1/udp/{silent.getsockname()[1]}/quic-v1/p2p/{tcp.split('/')[-1]}"
            env = os.environ.copy()
            env.pop("ANP_ROUNDS", None)
            log = subprocess.check_output(env=env, args=[sys.argv[2], blocked, tcp], text=True, timeout=130)
            if "fallback" not in log or "/tcp/" not in log:
                raise RuntimeError(log)
            print(log)
    finally:
        peer.stdin.close()
        peer.wait(timeout=5)
