"""Binary v1 framing. Validate application records separately."""
import struct
import zlib

_HEADER = struct.Struct(">2sBBIII")


def _check(code, channel, size):
    if code not in (1, 2, 3) or not 1 <= channel <= 0xffffffff:
        raise ValueError("invalid route")
    if not 1 <= size <= (32768 if code == 2 else 16384):
        raise ValueError("invalid size")


def encode(code: int, channel: int, payload: bytes, compression=False) -> bytes:
    _check(code, channel, len(payload))
    body = payload
    if compression and len(payload) >= 256:
        candidate = zlib.compress(payload, 1)
        if len(candidate) < len(payload):
            code |= 128
            body = candidate
    return _HEADER.pack(b"AN", 1, code, channel, len(body), len(payload)) + body


def decode(code: int, channel: int, frame: bytes, compression=False) -> bytes:
    if not 16 < len(frame) <= 65536:
        raise ValueError("invalid frame")
    magic, version, tag, route, size, raw = _HEADER.unpack_from(frame)
    _check(code, channel, raw)
    if (magic, version, tag & 127, route, size) != (b"AN", 1, code, channel, len(frame)-16):
        raise ValueError("header mismatch")
    body = frame[16:]
    if tag & 128:
        if not compression or size >= raw:
            raise ValueError("invalid compression")
        stream = zlib.decompressobj()
        body = stream.decompress(body, raw+1)
        if not stream.eof or stream.unused_data:
            raise ValueError("invalid stream")
    if len(body) != raw:
        raise ValueError("size mismatch")
    return body
