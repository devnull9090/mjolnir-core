# Halo 3 (MCC) cache files

What `crates/blam-cache/src/h3` reads, as measured on the installed MCC maps
(`halo3/maps`, build string `Dec 21 2023 22:31:37`). Everything here was read
off `guardian.map`, and the string id and shared-file parts again on
`zanzibar.map` and `shared.map`. All values are little-endian. Where a field's
meaning is a guess it says so.

Status: the container, tag index, names, string ids and the resource system
are read, and so are the structure BSP's render geometry and collision,
bitmaps, shader parameters and scenario placements. `mjolnir cache stage`
writes a staging from them ([h3_map_conversion.md](h3_map_conversion.md)).
The layouts of those tags and resources are written up where they are read,
in the module comments of `crates/blam-cache/src/h3`: `geometry.rs`,
`collision.rs`, `bitmap.rs` (bitmaps and render method tags) and
`scenario.rs`.

## Header (0x4000 bytes)

| offset | field |
|---|---|
| 0x000 | `head` |
| 0x004 | version, 13 (every MCC title) |
| 0x008 | file size (the file is not compressed as a whole) |
| 0x00C | MCC game index, 2 in the low byte |
| 0x010 | tag section's virtual offset (same value as section 2's) |
| 0x014 | tag section size |
| 0x020 / 0x024 / 0x028 / 0x02C | tag name count, name buffer, buffer size, name index |
| 0x030 / 0x034 / 0x038 / 0x03C | string id count, string buffer, buffer size, string index |
| 0x040 / 0x044 | string id set count (10), table of one u32 count per set |
| 0x0A0 | build date string |
| 0x0C0 | map name |
| 0x0E0 | scenario tag path |
| 0x2E0 | u64 virtual base of the tag section (0x1CCA10000 on guardian) |
| 0x2E8 | u64 virtual address of the tags header |
| 0x300.. | six (u64 address, u64 size) tag memory partitions; sizes sum to the tag section |
| 0x4CC | four u32 section masks: debug, resource, tag, localization |
| 0x4DC | four (u32 virtual offset, u32 size) sections, same order |
| 0x3FFC | `foot` |

A section's file offset is its virtual offset plus its mask (wrapping u32).
On guardian the four sections tile the file exactly from 0x4000 to the end,
in the order debug, resource, tag, localization. The name and string fields
at 0x24-0x44 are debug-section virtual offsets, so they take mask 0.

`shared.map` has no tags: every field is zero except the resource section
(mask 0x4000, virtual offset 0), so its resource data starts right behind the
header.

## Addresses

The tags header's own fields are 64-bit virtual addresses:
`file offset = address - base(0x2E0) + tag section file offset`.

Every pointer stored inside tag data (blocks, data references, the index's
instance addresses) is a u32 holding the address shifted right by two, so
`address = pointer << 2` in 64 bits, then as above.

## Tags header and index

At the address 0x2E8 gives: u64 group count, u64 groups address, u64 instance
count, u64 instances address, u64 global tag count, u64 global tags address,
u64 interop count, u64 interop address, u32 checksum, `tags`.

- Group, 16 bytes: fourcc, parent fourcc, grandparent fourcc, name string id.
- Instance, 8 bytes: i16 group index, u16 salt, u32 pointer. A datum is
  `salt << 16 | index`; all 6,915 resource owners on guardian agree with
  their instance's salt and group.
- Tag name `i` is at name buffer + u32 `name index[i]` (0xFFFFFFFF = none).
  Names and strings are stored in the clear.

## String ids

An id is `set << 16 | index` in its low 24 bits. The string table holds set
0's first `count[0]` strings, then sets 1 to 9 back to back, then the rest of
set 0 (the map's own strings). So:

- set 0, index below `count[0]`: table index = index;
- set 0, index at or above it: table index = index + sum of `count[1..]`;
- set `s` > 0: table index = `count[0]` + sum of `count[1..s]` + index.

Checked: the zone tag's seven resource type names and the group names
`scenario`, `scenario_structure_bsp` resolve on both maps (the shift is 0x88B
on both).

## Tag fields

- Block, 12 bytes: u32 count, u32 pointer, u32 zero.
- Tag reference, 16 bytes: fourcc, 8 zero bytes, datum.
- Data reference, 20 bytes: u32 size, 8 zero bytes, u32 pointer, u32 zero.

## Resources

Pixels, vertex and index buffers, animation data, sound data and some BSP
data are not in the tags. Two tags describe where they are.

### `play`: where the bytes are

| offset | block |
|---|---|
| +0x00 | codecs (16-byte ids; one on guardian) |
| +0x0C | shared files, 0x108 each: path [256] (`maps\shared.map`), 8 more bytes |
| +0x18 | pages, 0x58 each |
| +0x24, +0x30 | empty on guardian |
| +0x3C | segments, 0x10 each |

Page: u16 salt, u8 flags, i8 codec index, i16 shared file index (-1 = this
map), i16 (unknown), u32 offset from the holding file's resource section, u32
compressed size, u32 uncompressed size, u32 checksum, three 20-byte hashes.
A page whose two sizes differ is one raw deflate stream (no zlib header).

Segment: i16 primary page, i16 secondary page, i32 offset into the primary
page's uncompressed bytes, i32 offset into the secondary's, then 0xFFFFFFFF.
All 6,442 offsets on guardian fall inside their pages. No sizes are recorded,
so a segment's data runs from its offset to wherever its resource's control
data says.

### `zone`: what each resource is

| offset | field |
|---|---|
| +0x04 | resource types, 0x1C each: 16-byte id, u16s, name string id at +0x18 |
| +0x10 | interop types |
| +0x64 | resources, 0x40 each |
| +0x148 | data reference: every resource's control data, back to back |

Resource:

| offset | field |
|---|---|
| +0x00 | owner tag reference (null on unused entries) |
| +0x10 | u16 salt |
| +0x12 | i8 resource type index |
| +0x14 | u32 control data offset in the +0x148 blob, +0x18 its size |
| +0x20 | u16 flags |
| +0x22 | i16 segment index |
| +0x24 | u32 root location (same coding as a fixup value) |
| +0x28 | block of fixups, 8 bytes each: u32 control offset, u32 value |
| +0x34 | block of interop locations, 8 bytes each |

A fixup value's top three bits say what its low 29 bits are an offset into:
1 the control data, 2 the primary page data, 3 the secondary page data.
A block or data reference in control data keeps its count or size in
place; the fixup keyed by its pointer field's offset says where the
elements are. Page offsets count from the segment's offset in the page.

Types on guardian, by owner group: 0 bitmap textures (`bitm`), 1 render
geometry (`mode`, `sbsp`, `Lbsp`, `pmdf`), 2 constant buffers (shaders, particles, decals,
beams), 3 animation
(`jmad`), 4 sound (`snd!`, no control data), 5 and 6 `sbsp` only.

## Lightmap BSP (`Lbsp`)

Measured on guardian, zanzibar, sandbox, riverworld, construct and chill.

| Offset | Field |
|---|---|
| +0xE0 | tagref: the coefficient bitmap array (`..._16f_lp_array_dxt5`, 8 layers) |
| +0xF0 | tagref: the intensity bitmap array (`..._intensity_dxt5`, 2 layers) |
| +0x100 | block, one per instance (not decoded) |
| +0x10C | block, one per lightmapped cluster (not decoded) |
| +0x118 | block (not decoded) |
| +0x130 | the render geometry |

## Render model (`mode`)

Measured on guardian, zanzibar and sandbox.

| Offset | Field |
|---|---|
| +0x0C | regions, 0x10 each: string id name, permutations block at +0x04 |
| +0x1C | i32: the first instanced mesh |
| +0x20 | instance placements, 0x3C each: name, i32 node, 4x3 matrix |
| +0x30 | nodes, 0x60 each |
| +0x48 | materials, 0x24 each, shader tagref first |
| +0x64 | the render geometry |

A permutation (0x10) is a string id name, an i16 first mesh at +0x04 and a
u16 mesh count at +0x06. A node (0x60) is a name, an i16 parent at +0x04,
its translation in the parent's space at +0x0C and its rotation quaternion
(i, j, k, w) at +0x18. Parents come before their children. The vertex and
index buffers are the tag's own render geometry resource. A model has one
compression bounds element, which serves all of its meshes. The BSP has one
per mesh.

Two mesh fields in the render geometry: +0x2D is the u8 node index, 255
for none; +0x2E is the vertex type. Type 1 (rigid) stores its vertices in
its node's space. Type 2 (skinned, node 255) stores them in the model's
space at the rest pose.

The scenario's sky block is at +0x34, 0x14 per element, with the sky
object's tagref first. That tag's model (`hlmt`) leads to its `mode` at
+0x00.

## Atmosphere (`skya`)

The settings block is at +0x34, 0xA4 per element:

| Offset | Field |
|---|---|
| +0x04 | string id name |
| +0x08 | f32: sun pitch, degrees |
| +0x0C | f32: sun yaw, degrees |
| +0x10 | f32 x3: sun colour |
| +0x1C | f32: sun intensity |

| Map | First setting | Pitch/yaw | Intensity |
|---|---|---|---|
| guardian | `forest_base` | 56/30 | 0.95 |
| zanzibar | `haze` (one of three, same angles) | 40/175 | 7 |
| sandbox | `exterior` | 0/320 | 0.25 |
| riverworld | | 45/25 | |
| snowbound | | 75/70 | |

## Devices (machines and controls)

Measured on every MCC multiplayer map (bunkerworld, cyberdyne, deadlock,
docks, isolation, lockout, s3d_turf, s3d_waterfall, spacecamp, warehouse,
zanzibar have moving machines). `crate::h3::device` reads them.

Scenario blocks:

| Offset | Block |
|---|---|
| +0x12C | device groups, 0x28 each: name char[32], f32 initial value +0x20, u16 flags +0x24 |
| +0x138 | machines, 0x88 each; palette (0x10, tagref first) at +0x144 |
| +0x168 | controls, 0x78 each; palette at +0x174 |

A machine or control placement starts like every placed object (i16
palette index, i16 name index, u32 flags, position +0x08, rotation +0x14,
scale +0x20). Its device part sits 0x18 bytes later than Halo 2's: i16
power group +0x6C, i16 position group +0x6E, u32 device flags +0x70, and
the machine's or control's own u32 flags +0x74. Machine flag bit 0 (does
not operate automatically) is set on doors that only a switch opens
(bunkerworld's shutter doors) and clear on doors that open as a player
walks up (its tunnel doors).

Device tag fields, from the tag's start (the object part ends at +0xF8):

| Offset | Field |
|---|---|
| +0xF8 | u32 device flags |
| +0xFC / +0x100 | power transition rate, acceleration |
| +0x104 / +0x108 | position transition rate (1 / seconds; 900 for a time of 0), acceleration |
| +0x118, +0x128, +0x138, +0x148 | sound tagrefs: open, close, opened, closed |
| +0x158, +0x168 | depowered, repowered |
| +0x18C | f32 automatic activation radius |
| +0x190 | machine: i16 type (0 door, 1 platform, 2 gear); control: i16 type |
| +0x192 | machine: u16 flags; control: i16 triggers |
| +0x194 | machine: f32 door open time; control: f32 call value |
| +0x19C, +0x1AC, +0x1BC | control: on, off and deny sound tagrefs |

The object's model (`hlmt`, +0x34) names the render model at +0x00, the
collision model at +0x10 and the animation graph at +0x20.

### Animation graph (`jmad`)

| Offset | Field |
|---|---|
| +0x14 | nodes, 0x20 each: name, i16 next sibling +0x04, first child +0x06, parent +0x08 |
| +0x20 | sound references |
| +0x50 | animations, 0x88 each |
| +0xF8 | resource groups, 0x0C each: member count, u32 resource handle +0x04 |

An animation: string id name, u8 node count +0x0F, i16 frame count +0x10,
i8 type +0x12 (0 base, 1 overlay), i16 resource group +0x28 and member
+0x2A, frame events +0x2C. Every device animation seen (`device:position`)
is an overlay: its translation keys are added to the node's default
translation, and its rotation keys turn the node within its default
rotation (default * key). A graph's nodes are matched to the render
model's by name.

The resource (handle & 0xFFFF) has a root block of members, 0x30 each:
i16 frame count +0x08, u8 node count +0x0A, the sizes of the static node
flags (i8 +0x0C), animated node flags (i8 +0x0D), movement (i16 +0x0E),
pill (i16 +0x10) and static data (i16 +0x12), the animated data's size
(u32 +0x18), and the data at +0x1C: static codec block, animated codec
block, static node flags, animated node flags. Each set of node flags is
three bit fields (rotation, translation, scale), one bit a graph node,
each a whole number of u32s. The codecs are Halo 2's
([h2_cache_format.md](h2_cache_format.md)); device animations use codecs
3, 4 and 6. No device animation has static data, and only isolation's
flood door scales nodes.

### Collision model (`coll`)

Regions +0x20 (0x10: name, permutations +0x04); a permutation is 0x28
(name, BSPs +0x04); a BSP is 0x64: i16 node, then the eight collision
blocks from +0x04 in the structure BSP's resource layout
([collision.rs](../crates/blam-cache/src/h3/collision.rs)), here in the
tag itself. Each BSP is in its node's space.

### Skinned vertices

A skinned mesh's vertices (declaration 3, 44 bytes) carry four node
indices at bytes 36-39 and four weights at 40-43. Every machine seen
weights each vertex fully (255) to its first node, an index into the
render model's nodes.

## Sounds

MCC keeps Halo 3's sample data out of the map, in FMOD banks under
`halo3/fmod/pc/`: `sfx.fsb` (FSB5, 16421 subsongs on the current build,
FMOD Vorbis), plus `english.fsb` and the other language banks. Each bank
has a `.info` index beside it, with one 0x118-byte entry per subsong, in
order (subsong numbers start at 1):

| Offset | Field |
|---|---|
| +0x00 | u32: id |
| +0x04 | u32: size |
| +0x08 | u32: channels |
| +0x0C | u32: 2 |
| +0x18 | char[256]: source path |

A sound's permutations name these ids. Every one of guardian's 2148 `snd!`
tags resolves, each to a source under its own tag path.

### Sound (`snd!`, 0x24)

| Offset | Field |
|---|---|
| +0x00 | u16: flags |
| +0x02 | i8: class (index into `sncl`) |
| +0x03 | i8: pitch range count |
| +0x04 | i16: codec index |
| +0x06 | i16: first pitch range |
| +0x0C | i16: playback index |
| +0x0E | i16: scale index |

All of these index blocks of the one sound cache file gestalt (`ugh!`).
Its blocks start 4 bytes later than the Xbox layout because of a leading u32:

| Offset | Block | Element |
|---|---|---|
| +0x04 | codecs | 3 |
| +0x10 | playback | 0x44: min/max distance at 0x0C/0x10, gain (dB) at 0x1C, pitch bounds i16 x2 at 0x24 |
| +0x1C | scales | |
| +0x28 | import names | |
| +0x34 | pitch range parameters | |
| +0x40 | pitch ranges | 0x0C: u32 at 0x08 holds the first permutation (low 20 bits) and the count (next 6) |
| +0x4C | permutations | 0x14: bank id (u32) at 0x10 |

Sound classes (`sncl`, 0x98 each): max sounds per tag i16 at 0x00, min/max
distance at 0x3C/0x40. The gain at 0x10 reads -64 dB on the ambient
classes and is not used.

### Looping sound (`lsnd`, 0x40)

| Offset | Field |
|---|---|
| +0x0C, +0x10 | f32: min/max distance |
| +0x28 | tracks, 0x90 each: gain 0x08, fade in/out 0x0C/0x10; start, loop, end, alternate loop, alternate end references at 0x14/0x24/0x34/0x44/0x54 |
| +0x34 | detail sounds, 0x3C each: sound 0x04, period bounds 0x14, yaw/pitch/distance bounds 0x24/0x2C/0x34 |

### Where sounds are placed

- **Object attachments**: at +0xBC of every object tag, 0x20 each. The
  reference is at 0x00, the marker string id at 0x10 and the primary scale
  string id at 0x18.
- **Scenario sound scenery**: placements at +0x180 (0x70 each: palette i16
  at 0x00, position at 0x08, rotation at 0x14, min/max distance override at
  0x5C/0x60), palette at +0x18C.
- **BSP background sounds** (`sbsp`): the palette is at +0x118, 0x54 each.
  Each entry has a name string id at 0x00, a background loop (`lsnd`) at 0x1C,
  an inside loop at 0x2C and a cutoff distance at 0x3C. Clusters (+0xC4,
  0x118 each) choose one with the i16 at 0x1C, and -1 means none.
