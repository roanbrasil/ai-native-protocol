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

# Negative cases use only disposable peers in this process group.
import os

expired = subprocess.run(
    [exe, "receive", "tcp"], capture_output=True, timeout=10,
    env={**os.environ, "ANP_EXCHANGE_TIMEOUT_MS": "200"},
)
assert expired.returncode and b"Elapsed" in expired.stderr and not expired.stdout

def reject(address, payload):
    result = subprocess.run(
        [exe, "send", address], input=payload, capture_output=True, timeout=15,
    )
    if not result.returncode or result.stdout:
        raise RuntimeError("invalid exchange accepted")
    return result.stderr

peers = []
try:
    addresses = []
    for _ in range(2):
        proc = subprocess.Popen([exe, "receive", "tcp"], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        peers.append(proc)
        addresses.append(proc.stderr.readline().decode().strip())
    reject(addresses[0], b"{")
    wrong = addresses[0].rsplit("/", 1)[0] + "/" + addresses[1].rsplit("/", 1)[1]
    error = reject(wrong, sample.read_bytes())
    if b"WrongPeerId" not in error:
        raise RuntimeError(error)
finally:
    for proc in peers:
        proc.kill()
        proc.wait()
