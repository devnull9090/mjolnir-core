import { privateText } from "../asset-privacy";

export class PrivateAsset extends Error {}

/**
 * The streaming ZIP decoder exposes only local names and inflated data.
 * Independently verify both directories, including the bytes it skips.
 * The Hub packers write ordinary ZIP32 with known lengths, no extension
 * fields, no member comments and no archive comment.
 */
export class ArchiveLayout {
  private readonly names = new Map<string, { offset: number; flags: number; method: number; crc: number; packed: number; size: number }>();
  private readonly seen = new Set<string>();
  private readonly header = new Uint8Array(46 + 1024);
  private readonly view = new DataView(this.header.buffer);
  private readonly decoder = new TextDecoder("utf-8", { fatal: true });
  private have = 0;
  private want = 4;
  private skip = 0;
  private offset = 0;
  private directory = -1;
  private ended = false;

  push(bytes: Uint8Array) {
    let i = 0;
    while (i < bytes.length) {
      if (this.ended) throw new PrivateAsset();
      if (this.skip) {
        const n = Math.min(this.skip, bytes.length - i);
        this.skip -= n;
        this.offset += n;
        i += n;
        continue;
      }
      const n = Math.min(this.want - this.have, bytes.length - i);
      this.header.set(bytes.subarray(i, i + n), this.have);
      this.have += n;
      this.offset += n;
      i += n;
      if (this.have !== this.want) continue;
      const kind = this.view.getUint32(0, true);
      const local = kind === 0x04034b50;
      const central = kind === 0x02014b50;
      if (this.have === 4) {
        if (local && this.directory < 0) this.want = 30;
        else if (central) {
          if (this.directory < 0) this.directory = this.offset - 4;
          this.want = 46;
        } else if (kind === 0x06054b50) this.want = 22;
        else throw new Error("unsupported ZIP header");
        continue;
      }
      const start = this.offset - this.have;
      const u16 = (at: number) => this.view.getUint16(at, true);
      const u32 = (at: number) => this.view.getUint32(at, true);
      if (kind === 0x06054b50) {
        if (u16(20)) throw new PrivateAsset();
        if (u32(4) || u16(8) !== this.names.size || u16(10) !== this.names.size ||
            this.seen.size !== this.names.size || u32(16) !== this.directory || u32(12) !== start - this.directory) {
          throw new Error("invalid ZIP directory");
        }
        this.ended = true;
        continue;
      }
      const fixed = local ? 30 : 46;
      const base = local ? 0 : 2;
      const length = u16(base + 26);
      const flags = u16(base + 6);
      const method = u16(base + 8);
      if (u16(base + 28) || (central && u16(32))) throw new PrivateAsset();
      if (!length || length > 1024 || (flags & ~0x806) || (method !== 0 && method !== 8)) {
        throw new Error("unsupported ZIP member");
      }
      if (this.have === fixed) {
        this.want = fixed + length;
        continue;
      }
      const name = this.decoder.decode(this.header.subarray(fixed, fixed + length));
      if (privateText(name)) throw new PrivateAsset();
      const crc = u32(base + 14), packed = u32(base + 18), size = u32(base + 22);
      if (local) {
        if (this.names.size >= 2048 || this.names.has(name) || name.includes("\0") || (method === 0 && packed !== size)) {
          throw new Error("invalid or duplicate ZIP member");
        }
        this.names.set(name, { offset: start, flags, method, crc, packed, size });
        this.skip = packed;
      } else {
        const entry = this.names.get(name);
        if (!entry || this.seen.has(name) || u16(34) || u32(42) !== entry.offset ||
            entry.flags !== flags || entry.method !== method || entry.crc !== crc ||
            entry.packed !== packed || entry.size !== size) throw new Error("ZIP directories disagree");
        this.seen.add(name);
      }
      this.have = 0;
      this.want = 4;
    }
  }

  finish(sizes: Record<string, number>) {
    if (!this.ended || this.names.size !== Object.keys(sizes).length) throw new Error("incomplete ZIP");
    for (const [name, entry] of this.names) {
      if (sizes[name] !== entry.size) throw new Error("ZIP member length mismatch");
    }
  }
}
