"""Validate and time the same offer with one CLI process and with many."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time

exe = str(Path(sys.argv[1]).resolve())
offer = Path(__file__).with_name("offer.json").read_bytes().strip()
base = [exe, "--profile", "offer"]
count = 100
with tempfile.TemporaryDirectory() as tmp:
    peer = Path(tmp) / "peer.json"
    peer.write_bytes(subprocess.check_output(base + ["describe"], timeout=5))
    start = time.perf_counter_ns()
    single = [subprocess.check_output(base + ["pack-for", peer], input=offer, timeout=5)
              for _ in range(count)]
    fresh = time.perf_counter_ns() - start
    start = time.perf_counter_ns()
    batch = subprocess.check_output(base + ["pipe", peer], input=(offer + b"\n") * count, timeout=10)
    reused = time.perf_counter_ns() - start
    if batch.splitlines() != single:
        raise ValueError("wire mismatch")
    print(json.dumps(dict(records=count, fresh_ms=fresh / 1e6, pipe_ms=reused / 1e6)))
