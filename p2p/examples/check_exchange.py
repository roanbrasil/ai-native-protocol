"""Execute both transports using separate sender and receiver processes."""
import json
import subprocess
import sys
from pathlib import Path

exe = Path(sys.argv[1]).resolve()
sample = Path(__file__).resolve().parents[2] / "examples/split.json"
for transport in ("quic", "tcp"):
    with subprocess.Popen(
        [exe, "receive", transport], stdout=subprocess.PIPE, stderr=subprocess.PIPE
    ) as receiver:
        try:
            address = receiver.stderr.readline().decode().strip()
            if not address.startswith("/ip4/127.0.0.1/"):
                raise RuntimeError("receiver failed to report its address")
            subprocess.run(
                [exe, "send", address], input=sample.read_bytes(), check=True, timeout=15
            )
            body, errors = receiver.communicate(timeout=10)
            if receiver.returncode or json.loads(body) != json.loads(sample.read_bytes()):
                raise RuntimeError(f"{transport} exchange failed {errors!r}")
            print(transport, "split vote preserved")
        finally:
            if receiver.poll() is None:
                receiver.kill()
