// Remove non-pixel authoring metadata. Preserve IDAT, EXR payloads and their offsets.
import { readFileSync, writeFileSync } from "node:fs"
import { resolve } from "node:path"

function png(bytes) {
  if (!bytes.subarray(0, 8).equals(Buffer.from("89504e470d0a1a0a", "hex"))) throw Error("Invalid PNG")
  const keep = [bytes.subarray(0, 8)]
  for (let at = 8; at < bytes.length; ) {
    const end = at + 12 + bytes.readUInt32BE(at)
    const name = bytes.toString("latin1", at + 4, at + 8)
    if (end > bytes.length) throw Error("Truncated PNG")
    if (!["tEXt", "zTXt", "iTXt", "tIME", "eXIf"].includes(name)) keep.push(bytes.subarray(at, end))
    if (name === "IEND") {
      if (end !== at + 12) throw Error("Invalid PNG end")
      // A capture buffer can contain stale bytes beyond the last chunk.
      return Buffer.concat(keep)
    }
    at = end
  }
  throw Error("Missing PNG end")
}

function jpeg(bytes) {
  if (bytes.readUInt16BE(0) !== 0xffd8) throw Error("Invalid JPEG")
  const keep = [bytes.subarray(0, 2)]
  for (let at = 2; at < bytes.length; ) {
    if (bytes[at] !== 0xff) throw Error("Invalid JPEG header")
    const marker = bytes[at + 1]
    if (marker === 0xda) {
      // Copy the entire coded scan. This is for rendered images whose
      // pixels already have the right orientation.
      if (bytes.readUInt16BE(bytes.length - 2) !== 0xffd9) throw Error("Invalid JPEG end")
      return Buffer.concat([...keep, bytes.subarray(at)])
    }
    const size = bytes.readUInt16BE(at + 2)
    const end = at + 2 + size
    if (size < 2 || end > bytes.length) throw Error("Truncated JPEG")
    if (![0xe1, 0xed, 0xfe].includes(marker)) keep.push(bytes.subarray(at, end))
    at = end
  }
  throw Error("Missing JPEG data")
}

function exr(bytes) {
  if (bytes.readUInt32LE() !== 20000630 || (bytes.readUInt32LE(4) & 0x1000)) {
    throw Error("Expected a single-part OpenEXR")
  }
  let at = 8
  const word = () => {
    const end = bytes.indexOf(0, at)
    if (end < 0 || end - at > 255) throw Error("Invalid OpenEXR header")
    const value = bytes.toString("latin1", at, end)
    at = end + 1
    return value
  }
  for (;;) {
    const name = word()
    if (!name) return bytes
    const type = word()
    const size = bytes.readUInt32LE(at)
    at += 4
    if (at + size > bytes.length) throw Error("Truncated OpenEXR")
    if (type === "string" && /^(file|owner|author|comments|host|computer|software|capDate)$/i.test(name)) {
      // Fixed-width blanks leave the pixel data offset table intact.
      bytes.fill(32, at, at + size)
    }
    at += size
  }
}

const [, , input, output] = process.argv
if (!input || !output || resolve(input) === resolve(output)) {
  throw Error("Specify a source and a separate output file")
}
const bytes = readFileSync(input)
const clean = bytes[0] === 0x89 ? png(bytes) : bytes[0] === 0xff ? jpeg(bytes) : exr(bytes)
writeFileSync(output, clean)
