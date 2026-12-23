import { connect as tlsConnect, TLSSocket, ConnectionOptions } from "node:tls";
import { once } from "node:events";
import { encode, decode } from "./ai-native";

const profiles = [
  [],
  ["ayllu/aap/0.1", "debate.decision", "aap.tally"],
  ["ai-native/live/0.1", "run.snapshot", "run.sequence"],
  ["ai-native/offer/0.1", "service.offer", "offer.fixed-price"],
];
export type Endpoint = Pick<ConnectionOptions,"ca"|"cert"|"key"> & {
  host: string; port: number;
};

/** One reader per connection. Close on any error. */
export class Session {
  private pending = Buffer.alloc(0);
  private chunks: AsyncIterator<Buffer>;
  private compressed = false;
  private max = 0;
  get limit() { return this.max; }

  private constructor(private socket: TLSSocket, private code: number) {
    this.chunks = socket[Symbol.asyncIterator]();
  }
  close() { this.socket.destroy(); }

  private async read(size: number) {
    const result = Buffer.alloc(size);
    let offset = 0;
    while (offset < size) {
      if (!this.pending.length) {
        const chunk = await this.chunks.next();
        if (chunk.done) throw Error("truncated stream");
        this.pending = chunk.value;
      }
      const n = this.pending.copy(result, offset);
      offset += n;
      this.pending = this.pending.subarray(n);
    }
    return result;
  }

  static async connect(peer: Endpoint, code: number, compression = false) {
    if (![1,2,3].includes(code)) throw Error("invalid profile");
    const {host,port,ca,cert,key} = peer;
    const socket = tlsConnect({host,port,ca,cert,key,rejectUnauthorized:true});
    socket.on("error", () => socket.destroy());
    socket.setTimeout(10000, () => socket.destroy());
    const timer = setTimeout(() => socket.destroy(Error("hello timeout")),5000);
    try {
      await once(socket, "secureConnect");
      const session = new Session(socket,code);
      const [profile,operation,feature] = profiles[code];
      const local = {version:1, code, parent:"ai-native/0.1", profile, operation,
        requires:["thread","report-only",feature], max_bytes:code===2?32768:16384, zlib:compression};
      const data = Buffer.from(JSON.stringify(local));
      const header = Buffer.alloc(4);
      header.writeUInt32BE(data.length);
      socket.write(Buffer.concat([header,data]));
      const n = (await session.read(4)).readUInt32BE();
      if (!n || n>65536) throw Error("hello length");
      const text = new TextDecoder("utf-8",{fatal:true}).decode(await session.read(n));
      const remote = JSON.parse(text);
      // All v1 values are primitives or arrays of strings. Reject repeated keys.
      const keys = text.match(/"(?:[^"\\]|\\.)*"\s*:/g) ?? [];
      if (!remote || keys.length !== 8 || Object.keys(remote).length !== 8 ||
          typeof remote.zlib !== "boolean" || !Number.isInteger(remote.max_bytes) ||
          remote.max_bytes < 1 || remote.max_bytes > 65520 ||
          Object.entries(local).some(([k,v]) => k!=="zlib" && k!=="max_bytes" &&
            JSON.stringify(remote[k]) !== JSON.stringify(v))) throw Error("incompatible hello");
      session.max = Math.min(local.max_bytes,remote.max_bytes);
      session.compressed = compression && remote.zlib;
      return session;
    } catch (error) { socket.destroy(); throw error; }
    finally { clearTimeout(timer); }
  }
  static async discover(peer: Endpoint, code: number) {
    const s = await Session.connect(peer,code);
    try { return s.limit; } finally { s.close(); }
  }
  async send(channel:number, data:Uint8Array) {
    if (data.length>this.max) throw Error("peer limit");
    const frame = encode(this.code,channel,data,this.compressed);
    await new Promise<void>((resolve,reject) =>
      this.socket.write(frame, err => err ? reject(err) : resolve()));
  }
  async receive(channel:number) {
    const h = await this.read(16);
    const n = h.readUInt32BE(8), raw = h.readUInt32BE(12);
    if (!n || n>raw || raw>this.max) throw Error("frame size");
    return decode(this.code,channel,Buffer.concat([h,await this.read(n)]),this.compressed);
  }
}
