/** Unsigned v8 IoStore fixture with one byte of uncompressed data. */
export function fixtureToc(count = 1) {
  const bytes = new Uint8Array(144 + count * 46 + 12);
  const dv = new DataView(bytes.buffer);
  bytes.set(new TextEncoder().encode("-==--==--==--==-"));
  bytes[16] = 8;
  dv.setUint32(20, 144, true);
  dv.setUint32(24, count, true);
  dv.setUint32(28, 1, true);
  dv.setUint32(32, 12, true);
  dv.setUint32(44, 65536, true);
  dv.setUint32(52, 1, true);
  const block = 144 + count * 22;
  bytes[block + 5] = 1;
  bytes[block + 8] = 1;
  return bytes;
}
