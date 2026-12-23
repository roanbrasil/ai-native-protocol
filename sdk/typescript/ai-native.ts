import { deflateSync, inflateSync } from "node:zlib";

function check(code: number, channel: number, size: number) {
  if (
    ![1, 2, 3].includes(code) ||
    !Number.isInteger(channel) ||
    channel < 1 ||
    channel > 0xffffffff ||
    size < 1 ||
    size > (code === 2 ? 32768 : 16384)
  )
    throw Error("invalid route or size");
}

export function encode(
  code: number,
  channel: number,
  data: Uint8Array,
  compression = false,
): Buffer {
  check(code, channel, data.length);
  let body = data;
  if (compression && data.length >= 256) {
    const compressed = deflateSync(data, { level: 1 });
    if (compressed.length < data.length) {
      body = compressed;
      code |= 128;
    }
  }
  const frame = Buffer.alloc(16 + body.length);
  frame.set([65, 78, 1, code]);
  frame.writeUInt32BE(channel, 4);
  frame.writeUInt32BE(body.length, 8);
  frame.writeUInt32BE(data.length, 12);
  frame.set(body, 16);
  return frame;
}

export function decode(
  code: number,
  channel: number,
  frame: Buffer,
  compression = false,
): Buffer {
  if (frame.length <= 16 || frame.length > 65536) throw Error("invalid frame");
  const raw = frame.readUInt32BE(12);
  check(code, channel, raw);
  const body = frame.subarray(16);
  if (
    frame.readUIntBE(0, 3) !== 0x414e01 ||
    (frame[3] & 127) !== code ||
    frame.readUInt32BE(4) !== channel ||
    frame.readUInt32BE(8) !== body.length
  )
    throw Error("header mismatch");
  if (frame[3] & 128) {
    if (!compression || body.length >= raw) throw Error("invalid compression");
    const result = inflateSync(body, {
      info: true,
      maxOutputLength: raw,
    }) as unknown as { buffer: Buffer; engine: { bytesWritten: number } };
    if (
      result.engine.bytesWritten !== body.length ||
      result.buffer.length !== raw
    )
      throw Error("invalid stream");
    return result.buffer;
  }
  if (body.length !== raw) throw Error("size mismatch");
  return body;
}
