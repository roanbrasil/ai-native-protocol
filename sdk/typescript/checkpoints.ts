import { execFile } from "node:child_process";

/** Shared SQLite helper. Use trusted absolute paths and one consumer per source. */
export class Checkpoints {
  constructor(private helper: string, private database: string,
              private validator: string, private principal: string) {}

  private async count(mode: "pending"|"ack", data: Uint8Array): Promise<number> {
    if (!data.length || data.length > 65536) throw Error("invalid snapshot size");
    return new Promise((resolve, reject) => {
      const args = ["-B", this.helper, mode, "--", this.database, this.validator, this.principal];
      const child = execFile("python3", args, {timeout:20000}, (error, stdout) => {
        if (error) return reject(error);
        if (!/^\d+$/.test(stdout.trim()) || Number(stdout)>256) return reject(Error("invalid count"));
        resolve(Number(stdout));
      });
      child.stdin!.on("error", reject).end(data);
    });
  }

  pending(data: Uint8Array) { return this.count("pending",data); }
  acknowledge(data: Uint8Array) { return this.count("ack",data); }
}
