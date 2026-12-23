"""Check the fixed sample with Python and optionally an isolated offline Kubo repo."""

import argparse
import base64
import hashlib
import os
import subprocess
import tempfile
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("block", type=Path)
parser.add_argument("--kubo", action="store_true")
args = parser.parse_args()
raw = args.block.read_bytes()
cid = "b" + base64.b32encode(
    bytes.fromhex("01551220") + hashlib.sha256(raw).digest()
).decode().lower().rstrip("=")
if cid != "bafkreiheg5mqepmmmap5cokiz62n4qfuwsnjxs5hucageqa3ct4thu3jr4":
    raise SystemExit("unexpected sample block")
print(cid)
if args.kubo:
    with tempfile.TemporaryDirectory() as repo:

        def ipfs(*argv, data=None):
            return subprocess.check_output(
                ["ipfs", "--offline", *argv],
                input=data,
                timeout=30,
                env=dict(os.environ, IPFS_PATH=repo),
            )

        ipfs("init")
        stored = ipfs("block", "put", "--cid-codec=raw", "--mhtype=sha2-256", data=raw)
        if stored.decode().strip() != cid or ipfs("block", "get", cid) != raw:
            raise SystemExit("Kubo mismatch")
        print("Offline Kubo block round trip passed")
