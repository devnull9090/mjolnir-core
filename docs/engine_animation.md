# Animation graph, codecs, IK, and render state cache

Part of the [engine reference](engine_reference.md). This page documents how
`HaloSimulation_tag_release.dll` decodes `model_animation_graph` (`jmad`)
skeleton frames across all 10 compiled animation compression codecs
(`dll+0xc79890`, stride `0x58`), computes unit-normalized quaternions from
16-bit quantized rotations (`0x3d74d0`, `0x3dca50`), drives `_curve_codec`
(`0x3b3040`), classifies animation types, root movement (`frame_info_type`),
and IK chain event usages, and maintains the `cached object render states`
table (`TLS+0x218`, `0x1e8` × 1,024). It pairs with the on-disk tag layout
study in [model_animation_graph frames](jmad_format.md) and
[World state, datum tables, and UE5 actor sync](engine_world_sync.md).

| | |
|---|---|
| Subsystem | Animation codec dispatch table (`0xc79890`, 10 codecs `0..=9`), animation evaluator (`0x3b8120`), `_curve_codec` (`0x3b3040`), `cached object render states` (`TLS+0x218`, `0x455e24`), and resource codec backend (`0x431820`) |
| Tag data | `jmad` (`model_animation_graph`), `hlmt`/`mode` skeleton node tables, `animation_type_enum` (4), `frame_info_type_enum` (5), `animation_ik_chain_event_usage` (7), and 17-segment pageable resource blobs (`docs/jmad_format.md`) |
| Simulation code | `HaloSimulation_tag_release.dll`, CU4 (build pin below) |
| Our code | `crates/blam-sim/src/animation/` (`rvas.rs`, `codecs.rs`, `render_state.rs`, `pose.rs`), `crates/blam-jmad` |
| Tools | `cargo test -p blam-sim`, `mjolnir jmad` |
| Status | Full CU4 static trace of all 10 animation compression codecs (`0xc79890`, all 10 callback slots per codec), exact `i16 / 32767` + unit-normalized quaternion decompression math (`0x3d74d0`, `0x3dca50`), `_curve_codec` (`0x3b3040`), all animation/frame-info/IK enums, `cached object render states` (`TLS+0x218`), and the animation HaloScript audit (64 live, 8 stubbed); clean-room Rust model implemented and unit-tested in `crates/blam-sim`. |

Every claim carries one of four labels, defined in
[how to research and verify](engine_research_method.md):
**[traced]** read from the simulation's code, **[data]** measured on shipped
tags, **[live]** seen in the running game, **[inferred]** a reading that fits
the rest and has not been tested on its own.

## The idea in one paragraph

Every animated world object evaluates its skeleton from a `model_animation_graph`
(`jmad`) tag through a **10-entry codec dispatch table** at `dll+0xc79890`
(`stride 0x58` bytes per codec, `0..=9`), spanning uncompressed static (`1`)
and animated (`2`) poses, 8-byte quantized rotation-only (`3`), forward and
reverse byte/word keyframe codecs (`4..=7`), blend screens (`8`), and the
4.8 KB `WANG` spline `_curve_codec` (`9`, `0x3b3040`) **[traced, data]**. Each
codec exposes 10 uniform function slots (single-frame and interpolated
rotation/translation/scale getters, base/overlay node-range decompressors
invoked by `0x3b8120`, and compressor/validator hooks), and quantized codecs
explicitly scale signed 16-bit components by `1/32767` (`0x38000100`) and
re-normalize by `sqrt(sum * (1/32767)^2)` (`0x30800200`) to guarantee unit
quaternions **[traced]**. Resolved per-object render transforms and node caches
are stored in `cached object render states` (`TLS+0x218`, 1,024 entries ×
`0x1e8` B) and streamed to UE5 via `Host[29]` inside `0x11d20` **[traced]**.

## The tag data

Tag schema enumerations traced directly from `HaloSimulation_tag_release.dll`
and cross-checked against all 178 shipped CU4 `jmad` tags (8,354 animation
members in [jmad_format.md](jmad_format.md)) **[traced, data]**:

- **`animation_type_enum` (`dll+0xa0ddd0`, 4 values)**:
  `0: none`, `1: base`, `2: overlay`, `3: replacement`.
- **`frame_info_type_enum` (`dll+0xa0df18`, 5 values)**:
  `0: none` (`0` B/frame), `1: dx,dy` (`8` B/frame), `2: dx,dy,dyaw`
  (`12` B/frame), `3: dx,dy,dz,dyaw` (`16` B/frame), `4: dx,dy,dz,dangle-axis`
  (`24` B/frame).
- **`animation_ik_chain_type_enumeration` (`dll+0xa0c138`, 1 value)**:
  `0: standard`.
- **`animation_ik_chain_event_usage` (`dll+0xa0c0e8`, 7 values)**:
  `0: none`, `1: world`, `2: self`, `3: parent`, `4: primary weapon`,
  `5: secondary weapon`, `6: assassination`.
- **Shipped codec census (`docs/jmad_format.md`)**: every shipped member stores
  static poses in segment 0 with codec `1`, animated frames in segment 1 with
  codec `3` (3,193 members), codec `9` (5,141 members), or codec `8` (20
  members), plus uncompressed fallback frames in segment 6 with codec `2`
  (8,351 members) **[data]**.

## How the simulation uses it

### Build pin

| | |
|---|---|
| File | `Meteorite/Binaries/Win64/HaloSimulation_tag_release.dll` |
| Game build | CU4 (`config/hce-build.lock.json`) |
| Size | 14,668,560 bytes |
| SHA-256 | `C8C144404ADF61A9DE821C996682A7E66ABADD7E530397D3BBDE31C123203BF7` |
| Image base | `0x180000000` (all addresses below are RVAs) |

### Code map

| RVA | Role | Label |
|---|---|---|
| `0x0c79890` | `g_animation_codecs[10]`: 10 codec descriptor structs (`0..=9`), `0x58` B stride (name pointer + 10 function-pointer slots). | traced |
| `0x03b8120` | Animation pose evaluator dispatching codec slots `+0x38` (`decompress_base`) and `+0x40` (`decompress_overlay`). | traced |
| `0x03d74d0` | Codec `1` (`_uncompressed_static_data_codec`) rotation getter: decodes `4 × i16` at `block + 0x20 + node * 8` and unit-normalizes. | traced |
| `0x03dca50` | Codec `3` (`_8byte_quantized_rotation_only_codec`) rotation getter: decodes `4 × i16` at `block + 0x20 + node * rot_stride + frame * 8` and unit-normalizes. | traced |
| `0x03b3040` | Codec `9` (`_curve_codec`) compression/decode entry (`4,822` B) handling `WANG` spline animation tracks; runtime rotation getter at `0x3b43b0` → track evaluator `0x3b5690` → 6-byte packed quaternion decoder `0x3aeac0`, and node decompressors at `0x3dac40`/`0x3dae00`. | traced |
| `0x03d75d0` | Animation codec compressor dispatcher calling codec slot `+0x48`. | traced |
| `0x0431820` | Cache-file resource backend initializer (`"resource datums"`, `"resource codecs"`, `"resource locations"`, `"simple cache file builder resource backend"`). | traced |
| `0x0455e24` | Constructs `cached object render states` (`TLS+0x218`, `0x1e8` B × 1,024 = `0x400` slots); accessed by `0x455f16..0x456030`. | traced |
| `0x08f2580` / `0x08f24e8` | Exact float constants `1.0f / 32767.0f` (`0x38000100`) and `(1.0f / 32767.0f)^2` (`0x30800200`) used by quantized quaternion decoders. | traced |
| `0x0a0ddd0` / `0x0a0df18` / `0x0a0c0e8` | String tables for `animation_type_enum` (4), `frame_info_type_enum` (5), and `animation_ik_chain_event_usage` (7). | traced |

### All 10 compiled animation codecs (`dll+0xc79890`, stride `0x58`)

Every `0x58`-byte descriptor carries `+0x00` name pointer, `+0x08/+0x10/+0x18`
rotation/translation/scale getters, `+0x20/+0x28/+0x30` interpolated getters,
`+0x38/+0x40` base/overlay range decompressors, `+0x48` compressor, and `+0x50`
validator (`0x6130` no-op in release) **[traced]**:

| Id | RVA | Codec name | `get_rot` (`+0x08`) | `base_range` (`+0x38`) | `overlay_range` (`+0x40`) | `compress` (`+0x48`) |
|---:|---:|---|---:|---:|---:|---:|
| 0 | `0xc79890` | `_no_compression_codec` | `null` | `null` | `null` | `0x01e700` |
| 1 | `0xc798e8` | `_uncompressed_static_data_codec` | `0x3d74d0` | `0x3d86e0` | `0x3d86e0` | `0x01e700` |
| 2 | `0xc79940` | `_uncompressed_animated_data_codec` | `0x3dbbc0` | `0x3d88b0` | `0x3d88b0` | `0x01e700` |
| 3 | `0xc79998` | `_8byte_quantized_rotation_only_codec` | `0x3dca50` | `0x3d89d0` | `0x3d8bd0` | `0x3dbc40` |
| 4 | `0xc799f0` | `byte_keyframe_lightly_quantized` | `0x3de720` | `0x3d9040` | `0x3d9650` | `0x3dcb10` |
| 5 | `0xc79a48` | `word_keyframe_lightly_quantized` | `0x3e07e0` | `0x3d9c80` | `0x3da290` | `0x3debb0` |
| 6 | `0xc79aa0` | `reverse_byte_keyframe_lightly_quantized` | `0x3de720` | `0x3d9040` | `0x3d9650` | `0x3dd680` |
| 7 | `0xc79af8` | `reverse_word_keyframe_lightly_quantized` | `0x3e07e0` | `0x3d9c80` | `0x3da290` | `0x3df730` |
| 8 | `0xc79b50` | `_blend_screen_codec` | `0x3dbbc0` | `0x3d88b0` | `0x3da8c0` | `0x3dafb0` |
| 9 | `0xc79ba8` | `_curve_codec` | `0x3b43b0` | `0x3dac40` | `0x3dae00` | `0x3b3040` |

### Quantized quaternion decompression (`0x3d74d0` & `0x3dca50`)

Both Codec `1` (static) and Codec `3` (8-byte quantized rotation-only) decode
signed 16-bit quaternions using the exact floating-point sequence below
**[traced]**:

```text
const INV_32767    = f32::from_bits(0x38000100)  // 0x8f2580 = 1.0 / 32767.0
const INV_32767_SQ = f32::from_bits(0x30800200)  // 0x8f24e8 = (1.0 / 32767.0)^2

fn decode_quantized_quat(block, node_idx, frame_idx, is_static) -> [f32; 4]:
    offset = if is_static {
        0x20 + node_idx * 8                      // 0x3d74ec
    } else {
        rot_stride = *(u32*)(block + 0x14)       // 0x3dca5c
        0x20 + node_idx * rot_stride + frame_idx * 8
    }
    (ix, iy, iz, iw) = read_4xi16(block + offset)
    (fx, fy, fz, fw) = (ix as f32, iy as f32, iz as f32, iw as f32)
    norm = sqrt((fx*fx + fy*fy + fz*fz + fw*fw) * INV_32767_SQ)
    return [
        (fx * INV_32767) / norm,
        (fy * INV_32767) / norm,
        (fz * INV_32767) / norm,
        (fw * INV_32767) / norm,
    ]
```

### `_curve_codec` rotation track layout & Hermite spline math (`0x3b43b0` → `0x3b5690` → `0x3aeac0`)

Codec `9` (`_curve_codec`) indexes per-node tracks through an offset table at
`block + *(i32*)(block + 0x14)`, decodes 6-byte spherical-polar packed unit
quaternions (`0x3aeac0`), evaluates cubic Hermite rotation splines with 4-bit
signed tangent nibbles (`0x3b5690..0x3b5bc8`), and unit-normalizes the final
quaternion (`0x3b43e0..0x3b4428`) **[traced]**:

```text
const CURVE_C1 = f32::from_bits(0x3e124925)  // 0x8f27c8 = 1.0 / 7.0
const CURVE_C2 = f32::from_bits(0x3d2f8afa)  // 0x8f2718 = 3.0 / 70.0

fn decode_packed_rot_6b(p: *const i16) -> [f32; 4]:              // 0x3aeac0
    (a, b, c) = (p[0] as f32, p[1] as f32, p[2] as f32)
    r2_xy = max(0.0, 1.0 - a*a*INV_32767_SQ - b*b*INV_32767_SQ)
    t     = c * INV_32767
    w     = 2.0 * abs(t) - 1.0
    s     = sqrt(max(0.0, 1.0 - w*w))
    z_mag = sqrt(max(0.0, r2_xy * (1.0 - w*w)))
    return [s * a * INV_32767, s * b * INV_32767, if t < 0 { -z_mag } else { z_mag }, w]

fn curve_codec_get_rot(block, node_idx, frame_idx) -> [f32; 4]:  // 0x3b43b0
    table_off = *(i32*)(block + 0x14)
    track_rel = *(u32*)(block + table_off + node_idx * 4)
    track     = block + table_off + track_rel
    assert(track[0] == 0x52)                                     // 'R' rotation track
    if (track[4] & 0x01) != 0:                                   // uncompressed 6 B/frame
        q = decode_packed_rot_6b(track + 8 + frame_idx * 6)
    else:                                                        // cubic Hermite spline (0x3b56d2..0x3b5bc8)
        seg_count = *(i16*)(track + 2)
        // track[8 .. 8 + seg_count] holds u8 frame durations per segment
        (seg_idx, u) = find_segment_param(track + 8, seg_count, frame_idx)
        seg_base = track + 8 + seg_count + seg_idx * 10          // 10 B/segment
        q0 = decode_packed_rot_6b(seg_base)                      // start keyframe
        q1 = decode_packed_rot_6b(seg_base + 10)                 // end keyframe
        // seg_base[6..10]: 4 bytes = 8 signed 4-bit nibbles (hi=n0, lo=n1, each nibble - 7 in -7..=+8)
        (h00, h10, h01, h11) = (2u^3 - 3u^2 + 1, u^3 - 2u^2 + u, -2u^3 + 3u^2, u^3 - u^2)
        for k in 0..4:
            dq = q1[k] - q0[k]
            m0 = dq + abs(n0[k] * CURVE_C1) * n0[k] * CURVE_C2
            m1 = dq + abs(n1[k] * CURVE_C1) * n1[k] * CURVE_C2
            q[k] = h00*q0[k] + h10*m0 + h01*q1[k] + h11*m1
    return normalize(q)                                          // 0x3b43e0..0x3b4428
```

### HaloScript audit (animation)

Across `hs_function_table` (`0x81ba20`) and `hs_external_globals` (`0x7ee540`)
**[traced]**:

- **64 live / 8 stubbed functions**: `custom_animation*` (`0x1ba020..0x1ba6b0`),
  `scenery_animation_*` (`0x1b9520..0x1b9810`), `unit_set_animation_mode`
  (`0x1bcaa0`), `device_set_position_transition_time` (`0x1be270`), and
  `object_set_custom_animations_*` are **live**; `animation_capture_*` (4
  commands), `preferred_animation_list_clear`, `animation_stats_dump`,
  `unit_animation_forced_seat`, and `animation_cache_stats_reset` are
  **stubbed** at `0x1b2430`.
- **0 backed / 74 unbacked globals**: all `debug_animation_*`,
  `disable_unit_aim_screens`, `disable_unit_look_screens`, and
  `ik_chain_fixup_disable` globals are unbacked (`nullptr`).

## What a writer or hook must get right

1. **Always write non-zero quantized quaternions** **[traced]**. `0x3d74d0` and
   `0x3dca50` divide directly by `sqrt(sum * INV_32767_SQ)` without a zero
   guard; an all-zero `[0, 0, 0, 0]` i16 quaternion produces `NaN` in the node
   matrix. Use `[0, 0, 0, 32767]` for the identity rotation.
2. **Respect node-major layout and `rot_stride` at `block + 0x14`**
   **[traced, data]**. Codec `3` computes `node * *(u32*)(block + 0x14) + frame * 8`;
   mismatching `rot_stride` against `8 * frame_count` reads across adjacent
   nodes.
3. **Preserve `cached object render states` (`TLS+0x218`) cap of 1,024**
   **[traced]**. Scenes with more than 1,024 simultaneously rendered dynamic
   objects cannot cache per-object node state in `TLS+0x218` (`0x1e8` B each).

## Our implementation and how to run it

The clean-room Rust model lives in `crates/blam-sim/src/animation/`:

- `rvas.rs`: verified CU4 RVAs for `g_animation_codecs[10]`, pose evaluator
  `0x3b8120`, Codec `1`/`3`/`9` decoders, float constants `0x8f2580`/`0x8f24e8`,
  and `cached object render states` (`0x455e24`).
- `codecs.rs`: all 10 `AnimationCodecType` (`0..=9`), `ANIMATION_CODEC_STRIDE`
  (`0x58`), `ANIMATION_CODEC_SPECS`, `INV_32767`/`INV_32767_SQ`, bit-exact
  `decode_quantized_quaternion_i16` / `encode_quantized_quaternion_i16`,
  `AnimationType` (4), `FrameInfoType` (5, with exact per-frame byte strides),
  and `IkChainEventUsage` (7).
- `render_state.rs`: `CachedRenderStateConfig` (`TLS+0x218`, `0x1e8` B × 1,024)
  and `AnimationCodecHeader` (`0x20`-byte `#[repr(C)]` codec block header).
- `pose.rs`: executable Codec `1`/`2`/`3` frame decoders
  (`decode_codec1_static_rotation`, `decode_codec2_uncompressed_frame`,
  `decode_codec3_quantized_rotation`), bit-exact Codec `9` (`_curve_codec`)
  6-byte spherical-polar quaternion & `'R'` cubic Hermite spline decoders
  (`decode_curve_codec_quat6`, `encode_curve_codec_quat6`,
  `decode_curve_codec_rotation_track`, `decode_curve_codec_node_rotation`),
  quaternion/SLERP math (`quat_normalize`, `quat_mul`, `quat_rotate_vec3`,
  `quat_slerp`), hierarchical `SkeletonDef::evaluate_object_pose` and
  `compose_bone_transform`, `blend_poses`, and `decode_frame_info_delta`.

Verify with:

```powershell
cargo test -p blam-sim
```

## Open questions

- **Exact field layout of the `0x1e8`-byte `cached object render states` entry
  (`TLS+0x218`)**: we traced its constructor (`0x455e24`) and accessors
  (`0x455f16..0x456030`), not every lighting/permutation cache field inside
  `0x1e8` B. *Why it matters:* inspecting live per-object shader/lighting cache
  state in `blam-live`. *How to settle:* disassemble `0x454e60` (`1,809` B) and
  `0x456210` (`1,581` B).

## History

- **2026-12-05 (update 3)**: Settled exact `_curve_codec` 6-byte spherical-polar
  quaternion math (`0x3aeac0`) and cubic Hermite spline nibble formula
  (`0x3b5690..0x3b5bc8`, constants `0x8f27c8` & `0x8f2718`), and implemented
  them in `crates/blam-sim/src/animation/pose.rs`.
- **2026-12-05 (update 2)**: Added executable `jmad` Codec `1`/`2`/`3` pose
  decoders, hierarchical skeleton evaluation, SLERP blending, and root-motion
  delta decoding in `crates/blam-sim/src/animation/pose.rs`.
- **2026-12-05 (update)**: Settled `_curve_codec` rotation track layout
  (`0x3b43b0` → `0x3b5690` → `0x3aeac0`: `'R'` `0x52` track header, bit `0`
  6-byte uncompressed vs `u8` duration table + 10-byte spline segments).
- **2026-12-05**: Full CU4 static trace of all 10 compiled animation codecs
  (`0xc79890`, stride `0x58`), exact `i16 / 32767` unit-normalized quaternion
  decompression (`0x3d74d0`, `0x3dca50`), `_curve_codec` (`0x3b3040`), tag
  enums (`0xa0ddd0`, `0xa0df18`, `0xa0c0e8`), `cached object render states`
  (`TLS+0x218`), and animation HS audit; added `crates/blam-sim/src/animation/`.
