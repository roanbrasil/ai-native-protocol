"""Async binary v1 sessions over authenticated TLS. Python 3.10+."""
import asyncio
import json
import ssl
import struct
from dataclasses import dataclass
from contextlib import asynccontextmanager

from ai_native import encode, decode

_PROFILES = {
    1: ("ayllu/aap/0.1", "debate.decision", "aap.tally"),
    2: ("ai-native/live/0.1", "run.snapshot", "run.sequence"),
    3: ("ai-native/offer/0.1", "service.offer", "offer.fixed-price"),
}


def hello(code, compression=False):
    profile, operation, feature = _PROFILES[code]
    return dict(version=1, code=code, parent="ai-native/0.1", profile=profile,
                operation=operation, requires=["thread", "report-only", feature],
                max_bytes=32768 if code == 2 else 16384, zlib=compression)


def _unique(fields):
    obj = dict(fields)
    if len(obj) != len(fields):
        raise ValueError("duplicate key")
    return obj


@dataclass
class Session:
    reader: asyncio.StreamReader
    writer: asyncio.StreamWriter
    code: int
    limit: int
    compression: bool

    async def send(self, channel, data):
        if len(data) > self.limit:
            raise ValueError("peer limit")
        self.writer.write(encode(self.code, channel, data, self.compression))
        await self.writer.drain()

    async def receive(self, channel):
        header = await self.reader.readexactly(16)
        size, raw = struct.unpack_from(">II", header, 8)
        if not 0 < size <= raw <= self.limit:
            raise ValueError("frame limit")
        body = await self.reader.readexactly(size)
        return decode(self.code, channel, header + body, self.compression)


async def negotiate(reader, writer, code, compression=False, *, responder=False):
    """Only the server may use responder=True. Caller owns authentication and timeout."""
    local = hello(code, compression)
    data = json.dumps(local).encode()
    async def send_hello():
        writer.write(struct.pack(">I", len(data)) + data)
        await writer.drain()

    if not responder:
        await send_hello()
    size, = struct.unpack(">I", await reader.readexactly(4))
    if not 0 < size <= 65536:
        raise ValueError("hello size")
    remote = json.loads((await reader.readexactly(size)).decode(), object_pairs_hook=_unique)
    if (not isinstance(remote, dict) or remote.keys() != local.keys()
            or any(type(remote[k]) is not type(v) for k, v in local.items())
            or any(remote[k] != v for k, v in local.items() if k not in ("max_bytes", "zlib"))
            or not 0 < remote["max_bytes"] <= 65520):
        raise ValueError("incompatible hello")
    # A discovery client can close immediately after receiving our hello.
    # Read and validate its entire request before allowing that close.
    if responder:
        await send_hello()
    return Session(reader, writer, code, min(local["max_bytes"], remote["max_bytes"]),
                   compression and remote["zlib"])


@asynccontextmanager
async def connect(host, port, context, code, compression=False, timeout=5):
    if context.verify_mode != ssl.CERT_REQUIRED or not context.check_hostname:
        raise ValueError("verified TLS required")
    reader, writer = await asyncio.wait_for(
        asyncio.open_connection(host, port, ssl=context), timeout)
    try:
        yield await asyncio.wait_for(negotiate(reader, writer, code, compression), timeout)
    finally:
        writer.close()
        try:
            await asyncio.wait_for(writer.wait_closed(), timeout)
        except (OSError, asyncio.TimeoutError):
            pass


async def discover(peers, context, code, timeout=5):
    """Probe configured endpoints in parallel. Never follow peer-supplied URLs."""
    async def probe(endpoint):
        try:
            async with connect(*endpoint, context, code, timeout=timeout) as session:
                return endpoint, session.limit
        except (OSError, ValueError, asyncio.TimeoutError, asyncio.IncompleteReadError):
            return endpoint, None

    if len(peers) > 64:
        raise ValueError("probe limit")
    return dict(await asyncio.gather(*(probe(p) for p in peers)))


async def subscribe(endpoint, context, code, channel, *, retries=3, timeout=10):
    """Reconnect a read-only subscription. Consumers deduplicate snapshots."""
    for attempt in range(retries + 1):
        try:
            async with connect(*endpoint, context, code, timeout=timeout) as session:
                while True:
                    yield await asyncio.wait_for(session.receive(channel), timeout)
        except ssl.SSLError:
            raise
        except (ConnectionError, asyncio.TimeoutError, asyncio.IncompleteReadError):
            if attempt == retries:
                raise
            await asyncio.sleep(min(2, .1 * 2 ** attempt))
