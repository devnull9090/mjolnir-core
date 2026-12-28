// The shared objective has no team bitmap. Draw its own silver cloth and
// gold compass at package time. Only Node 22 is needed on the build worker.
import { writeFileSync } from "node:fs"
import { crc32, deflateSync } from "node:zlib"

const [width, height] = [320, 256]
const silver = [222, 227, 224], ink = [29, 43, 54], gold = [246, 179, 56], white = [252, 245, 211]

function colour(x, y) {
  const edge = Math.min(x, y, width - x, height - y)
  if (edge < 13) return edge >= 4 && edge < 9 ? gold : ink
  if (edge >= 17 && edge < 19) return ink
  const u = Math.abs(x - width / 2), v = Math.abs(y - height / 2)
  const r = Math.hypot(u, v)
  const ray = Math.max(u, v) + 2.8 * Math.min(u, v)
  if (ray < 99) {
    if (ray >= 89) return ink
    if (ray >= 79) return white
    if (u + v < 14) return ink
    return u > v ? gold : white
  }
  if (r < 55) return ink
  if (r < 64) return gold
  if (r < 71) return ink
  if (u + v < 111 && u + v > 92) return ink
  return silver
}

// A small repeating weave and broad folds keep the unlit reverse side
// legible. The material supplies motion on the pole and in first person.
const row = 1 + width * 3
const pixels = Buffer.alloc(row * height)
for (let y = 0; y < height; ++y) {
  for (let x = 0; x < width; ++x) {
    const base = colour(x + 0.5, y + 0.5)
    const fold = Math.sin(0.073 * x + 1.3 * Math.sin(y / 67) + 0.024 * y)
    const weave = ((x + 3 * y) % 7) / 130
    const light = 0.925 + 0.067 * fold - 0.04 * Math.cos(0.027 * x - 0.058 * y) + weave
    for (let c = 0; c < 3; ++c)
      pixels[y * row + 1 + 3 * x + c] = Math.min(255, Math.round(light * base[c]))
  }
}

// RGB PNG with unfiltered rows. No source file or metadata is embedded.
function chunk(type, data) {
  const part = Buffer.alloc(12 + data.length)
  part.writeUInt32BE(data.length)
  part.write(type, 4)
  data.copy(part, 8)
  part.writeUInt32BE(crc32(part.subarray(4, -4)), part.length - 4)
  return part
}

const header = Buffer.alloc(13)
header.writeUInt32BE(width)
header.writeUInt32BE(height, 4)
header.set([8, 2], 8)
writeFileSync(process.argv[2], Buffer.concat([
  Buffer.from("89504e470d0a1a0a", "hex"),
  chunk("IHDR", header), chunk("IDAT", deflateSync(pixels)), chunk("IEND", Buffer.alloc(0)),
]))
