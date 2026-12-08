#!/usr/bin/env python3
"""Stage and cook skinned glTF 2.0 assets and animations for UE 5.5.

Works in two modes:
  1. Stock Python 3 mode: parses staged .gltf/.glb files and
     manifest.json["animation_graphs"] (plus optional placement.json), validates
     skeleton hierarchy, skin bindings, vertex weights, inverse bind matrices,
     and animation samplers, and emits skinned_anims.json.
  2. UE 5.5 Editor mode (--cook, guarded by `try: import unreal`): imports
     validated skeletal meshes, skeletons, and animation sequences into
     /Game/MJOLNIR/Maps/<CODE>/Anims/ and saves cooked packages.

Usage:
    python tools/level/import_skinned_anims.py --staging <dir> --code <CODE> --out <skinned_anims.json> [--cook]
"""
from __future__ import annotations

import argparse
import base64
from dataclasses import dataclass, field
import json
import math
import os
import re
import struct
import sys
from typing import Any

try:
    import unreal  # type: ignore
except ImportError:
    unreal = None


GLB_MAGIC = 0x46546C67
GLB_VERSION = 2
GLB_CHUNK_JSON = 0x4E4F534A
GLB_CHUNK_BIN = 0x004E4942

COMPONENT_TYPES: dict[int, tuple[str, int]] = {
    5120: ("b", 1),   # BYTE
    5121: ("B", 1),   # UNSIGNED_BYTE
    5122: ("h", 2),   # SHORT
    5123: ("H", 2),   # UNSIGNED_SHORT
    5125: ("I", 4),   # UNSIGNED_INT
    5126: ("f", 4),   # FLOAT
}

ACCESSOR_TYPE_COUNTS: dict[str, int] = {
    "SCALAR": 1,
    "VEC2": 2,
    "VEC3": 3,
    "VEC4": 4,
    "MAT2": 4,
    "MAT3": 9,
    "MAT4": 16,
}

EVENT_KIND_MAP: dict[str, str] = {
    "sound": "Sound",
    "effect": "Effect",
    "dialogue": "Dialogue",
    "left_foot": "LeftFoot",
    "leftfoot": "LeftFoot",
    "right_foot": "RightFoot",
    "rightfoot": "RightFoot",
}

DEFAULT_FPS = 30.0
_LOOP_KEYWORDS = ("idle", "loop", "cycle", "move", "walk", "run", "hover", "crouch")
_ONESHOT_KEYWORDS = ("device:position", "melee", "fire", "reload", "enter", "exit", "open", "close", "death", "die")


class SkinnedValidationError(ValueError):
    """Raised when a staged skinned glTF/glb fails structural validation."""


@dataclass
class FrameEventPlan:
    kind: str
    frame: int
    time_sec: float
    reference_index: int = -1
    tag_path: str | None = None
    marker: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "kind": self.kind,
            "frame": self.frame,
            "time_sec": self.time_sec,
            "reference_index": self.reference_index,
            "tag_path": self.tag_path,
            "marker": self.marker,
        }


@dataclass
class ClipPlan:
    name: str
    slug: str
    ue_asset: str
    duration: float
    fps: float
    frame_count: int
    loop: bool
    anim_type: int = 0
    events: list[FrameEventPlan] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "name": self.name,
            "slug": self.slug,
            "ue_asset": self.ue_asset,
            "duration": self.duration,
            "fps": self.fps,
            "frame_count": self.frame_count,
            "loop": self.loop,
            "anim_type": self.anim_type,
            "events": [e.to_dict() for e in self.events],
        }


@dataclass
class SkinnedAssetPlan:
    gltf: str
    gltf_abs_path: str
    stem: str
    ue_folder: str
    skeletal_mesh: str
    skeleton: str
    tag_path: str = ""
    animation_graph_tag: str = ""
    joint_count: int = 0
    has_rigid_node_skin: bool = False
    has_per_mesh_node_map: bool = False
    clips: list[ClipPlan] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "gltf": self.gltf,
            "stem": self.stem,
            "ue_folder": self.ue_folder,
            "skeletal_mesh": self.skeletal_mesh,
            "skeleton": self.skeleton,
            "tag_path": self.tag_path,
            "animation_graph_tag": self.animation_graph_tag,
            "joint_count": self.joint_count,
            "has_rigid_node_skin": self.has_rigid_node_skin,
            "has_per_mesh_node_map": self.has_per_mesh_node_map,
            "clips": [c.to_dict() for c in self.clips],
        }


def sanitize_ue_name(name: str, fallback: str = "Asset") -> str:
    """Convert an arbitrary tag/clip/model name into a valid UE asset leaf."""
    cleaned = re.sub(r"[^A-Za-z0-9_]+", "_", str(name or "").strip()).strip("_")
    if not cleaned:
        return fallback
    if cleaned[0].isdigit():
        cleaned = "A_" + cleaned
    return cleaned


def sanitize_code(code: str) -> str:
    """Normalize map code for /Game/MJOLNIR/Maps/<CODE>/Anims."""
    cleaned = re.sub(r"[^A-Za-z0-9_]+", "_", str(code or "").strip()).strip("_")
    return cleaned.upper() if cleaned else "MAP"


def normalize_event_kind(raw_kind: Any) -> str:
    """Normalize frame event kinds across Blam snake_case and PascalCase."""
    key = str(raw_kind or "").strip()
    mapped = EVENT_KIND_MAP.get(key.lower())
    if mapped:
        return mapped
    raise SkinnedValidationError(f"unsupported frame event kind {raw_kind!r}")


def normalize_frame_event(ev: dict[str, Any], fps: float) -> FrameEventPlan:
    """Normalize one staged animation frame event record."""
    kind = normalize_event_kind(ev.get("kind"))
    frame = int(ev.get("frame", 0))
    safe_fps = fps if math.isfinite(fps) and fps > 0.0 else DEFAULT_FPS
    raw_t = ev.get("time_sec")
    time_sec = float(raw_t) if raw_t is not None else (frame / safe_fps)
    if not math.isfinite(time_sec) or time_sec < 0.0:
        time_sec = max(0.0, frame / safe_fps)
    ref_idx = int(ev.get("reference_index", -1))
    tag_path = ev.get("tag_path")
    marker = ev.get("marker")
    return FrameEventPlan(
        kind=kind,
        frame=frame,
        time_sec=round(time_sec, 6),
        reference_index=ref_idx,
        tag_path=str(tag_path) if tag_path is not None else None,
        marker=str(marker) if marker is not None else None,
    )


def infer_clip_loop(name: str, clip_meta: dict[str, Any] | None = None) -> bool:
    """Infer whether an animation clip should loop from explicit metadata or name."""
    if clip_meta and "loop" in clip_meta and clip_meta["loop"] is not None:
        return bool(clip_meta["loop"])
    low = str(name or "").strip().lower()
    if any(k in low for k in _ONESHOT_KEYWORDS):
        return False
    if any(k in low for k in _LOOP_KEYWORDS):
        return True
    return False


def _decode_data_uri(uri: str) -> bytes:
    if not uri.startswith("data:"):
        raise SkinnedValidationError(f"unsupported non-data URI in buffer loader: {uri}")
    header, _, payload = uri.partition(",")
    if ";base64" not in header:
        raise SkinnedValidationError("data URI buffer must be base64 encoded")
    try:
        return base64.b64decode(payload)
    except Exception as exc:
        raise SkinnedValidationError(f"invalid base64 buffer data URI: {exc}") from exc


def load_gltf_or_glb(path: str) -> tuple[dict[str, Any], list[bytes]]:
    """Load a glTF 2.0 .gltf or .glb file and its binary buffers."""
    ext = os.path.splitext(path)[1].lower()
    base_dir = os.path.dirname(os.path.abspath(path))
    bin_chunk: bytes | None = None

    if ext == ".glb":
        with open(path, "rb") as f:
            raw = f.read()
        if len(raw) < 12:
            raise SkinnedValidationError(f"{path}: truncated GLB header")
        magic, version, total_len = struct.unpack_from("<III", raw, 0)
        if magic != GLB_MAGIC or version != GLB_VERSION:
            raise SkinnedValidationError(f"{path}: invalid GLB header")
        if total_len > len(raw):
            raise SkinnedValidationError(f"{path}: GLB length exceeds file size")
        offset = 12
        doc: dict[str, Any] | None = None
        while offset + 8 <= total_len:
            chunk_len, chunk_type = struct.unpack_from("<II", raw, offset)
            offset += 8
            if offset + chunk_len > total_len:
                raise SkinnedValidationError(f"{path}: truncated GLB chunk")
            chunk_data = raw[offset:offset + chunk_len]
            offset += chunk_len
            if chunk_type == GLB_CHUNK_JSON and doc is None:
                doc = json.loads(chunk_data.decode("utf-8"))
            elif chunk_type == GLB_CHUNK_BIN and bin_chunk is None:
                bin_chunk = chunk_data
        if doc is None:
            raise SkinnedValidationError(f"{path}: missing JSON chunk in GLB")
    else:
        with open(path, "r", encoding="utf-8") as f:
            doc = json.load(f)

    if not isinstance(doc, dict):
        raise SkinnedValidationError(f"{path}: glTF root must be a JSON object")

    buffers: list[bytes] = []
    for idx, buf_def in enumerate(doc.get("buffers") or []):
        uri = buf_def.get("uri")
        if uri is None:
            if idx == 0 and bin_chunk is not None:
                buffers.append(bin_chunk)
            else:
                raise SkinnedValidationError(f"{path}: buffer {idx} missing URI and no GLB BIN chunk")
        elif uri.startswith("data:"):
            buffers.append(_decode_data_uri(uri))
        else:
            buf_path = os.path.join(base_dir, uri)
            if not os.path.isfile(buf_path):
                raise SkinnedValidationError(f"{path}: missing buffer file {uri}")
            with open(buf_path, "rb") as bf:
                buffers.append(bf.read())

    return doc, buffers


def read_accessor(doc: dict[str, Any], buffers: list[bytes], accessor_idx: int) -> tuple[list[tuple[float, ...]], dict[str, Any]]:
    """Decode a glTF accessor into a list of component tuples."""
    accessors = doc.get("accessors") or []
    views = doc.get("bufferViews") or []
    if not isinstance(accessor_idx, int) or accessor_idx < 0 or accessor_idx >= len(accessors):
        raise SkinnedValidationError(f"invalid accessor index {accessor_idx!r}")
    acc = accessors[accessor_idx]
    comp_type = acc.get("componentType")
    acc_type = acc.get("type")
    count = acc.get("count")
    if comp_type not in COMPONENT_TYPES:
        raise SkinnedValidationError(f"accessor {accessor_idx}: unsupported componentType {comp_type!r}")
    if acc_type not in ACCESSOR_TYPE_COUNTS:
        raise SkinnedValidationError(f"accessor {accessor_idx}: unsupported type {acc_type!r}")
    if not isinstance(count, int) or count < 0:
        raise SkinnedValidationError(f"accessor {accessor_idx}: invalid count {count!r}")

    fmt_char, comp_size = COMPONENT_TYPES[comp_type]
    num_comps = ACCESSOR_TYPE_COUNTS[acc_type]
    normalized = bool(acc.get("normalized", False))

    view_idx = acc.get("bufferView")
    if view_idx is None:
        zeros = (0.0,) * num_comps
        return [zeros for _ in range(count)], acc
    if not isinstance(view_idx, int) or view_idx < 0 or view_idx >= len(views):
        raise SkinnedValidationError(f"accessor {accessor_idx}: invalid bufferView {view_idx!r}")
    view = views[view_idx]
    buf_idx = view.get("buffer", 0)
    if not isinstance(buf_idx, int) or buf_idx < 0 or buf_idx >= len(buffers):
        raise SkinnedValidationError(f"accessor {accessor_idx}: invalid buffer {buf_idx!r}")
    buf = buffers[buf_idx]

    view_offset = int(view.get("byteOffset", 0))
    acc_offset = int(acc.get("byteOffset", 0))
    elem_bytes = comp_size * num_comps
    stride = int(view.get("byteStride") or elem_bytes)
    if stride < elem_bytes:
        raise SkinnedValidationError(f"accessor {accessor_idx}: byteStride {stride} < element size {elem_bytes}")

    start = view_offset + acc_offset
    if count > 0 and (start < 0 or start + (count - 1) * stride + elem_bytes > len(buf)):
        raise SkinnedValidationError(f"accessor {accessor_idx}: out of buffer bounds")

    fmt = "<" + fmt_char * num_comps
    out: list[tuple[float, ...]] = []
    for i in range(count):
        vals = struct.unpack_from(fmt, buf, start + i * stride)
        if normalized:
            if comp_type == 5121:
                vals = tuple(v / 255.0 for v in vals)
            elif comp_type == 5123:
                vals = tuple(v / 65535.0 for v in vals)
            elif comp_type == 5120:
                vals = tuple(max(v / 127.0, -1.0) for v in vals)
            elif comp_type == 5122:
                vals = tuple(max(v / 32767.0, -1.0) for v in vals)
        out.append(vals)
    return out, acc


def validate_node_hierarchy(doc: dict[str, Any]) -> list[int | None]:
    """Validate glTF node parent/child tree and detect any cycle."""
    nodes = doc.get("nodes") or []
    n = len(nodes)
    parents: list[int | None] = [None] * n

    for parent_idx, node in enumerate(nodes):
        children = node.get("children") or []
        if not isinstance(children, list):
            raise SkinnedValidationError(f"node {parent_idx} children must be a list")
        for child_idx in children:
            if not isinstance(child_idx, int) or isinstance(child_idx, bool) or child_idx < 0 or child_idx >= n:
                raise SkinnedValidationError(f"node {parent_idx} has out-of-range child index {child_idx!r}")
            if child_idx == parent_idx:
                raise SkinnedValidationError(f"skeleton cycle detected: node {parent_idx} is its own child")
            if parents[child_idx] is not None:
                raise SkinnedValidationError(
                    f"node {child_idx} has multiple parents ({parents[child_idx]} and {parent_idx})"
                )
            parents[child_idx] = parent_idx

    # 3-color cycle detection across parent links (handles disconnected cycles too).
    visit_state = [0] * n
    for start in range(n):
        if visit_state[start] != 0:
            continue
        cur: int | None = start
        trail: list[int] = []
        while cur is not None and visit_state[cur] == 0:
            visit_state[cur] = 1
            trail.append(cur)
            cur = parents[cur]
        if cur is not None and visit_state[cur] == 1:
            raise SkinnedValidationError(f"skeleton cycle detected involving node {cur}")
        for idx in trail:
            visit_state[idx] = 2

    return parents


def validate_skins(doc: dict[str, Any], buffers: list[bytes]) -> list[dict[str, Any]]:
    """Validate skin joint indices and inverseBindMatrices finiteness."""
    nodes = doc.get("nodes") or []
    n_nodes = len(nodes)
    skins = doc.get("skins") or []
    validated: list[dict[str, Any]] = []

    for s_idx, skin in enumerate(skins):
        joints = skin.get("joints")
        if not isinstance(joints, list) or len(joints) == 0:
            raise SkinnedValidationError(f"skin {s_idx}: joints must be a non-empty list")
        seen_joints: set[int] = set()
        for j in joints:
            if not isinstance(j, int) or isinstance(j, bool) or j < 0 or j >= n_nodes:
                raise SkinnedValidationError(f"skin {s_idx}: invalid joint node index {j!r}")
            if j in seen_joints:
                raise SkinnedValidationError(f"skin {s_idx}: duplicate joint node index {j}")
            seen_joints.add(j)

        skel = skin.get("skeleton")
        if skel is not None:
            if not isinstance(skel, int) or isinstance(skel, bool) or skel < 0 or skel >= n_nodes:
                raise SkinnedValidationError(f"skin {s_idx}: invalid skeleton root index {skel!r}")

        ibm_idx = skin.get("inverseBindMatrices")
        if ibm_idx is not None:
            matrices, acc = read_accessor(doc, buffers, ibm_idx)
            if acc.get("type") != "MAT4" or acc.get("componentType") != 5126:
                raise SkinnedValidationError(f"skin {s_idx}: inverseBindMatrices must be MAT4 FLOAT")
            if len(matrices) < len(joints):
                raise SkinnedValidationError(
                    f"skin {s_idx}: inverseBindMatrices count {len(matrices)} < joint count {len(joints)}"
                )
            for m_i, mat in enumerate(matrices):
                if not all(math.isfinite(v) for v in mat):
                    raise SkinnedValidationError(
                        f"skin {s_idx}: non-finite value in inverseBindMatrices[{m_i}]"
                    )

        validated.append({"joints": joints, "joint_count": len(joints)})
    return validated


def _resolve_mesh_skin_joint_counts(doc: dict[str, Any]) -> dict[int, int]:
    """Map mesh index -> maximum valid joint index count from referencing skins."""
    skins = doc.get("skins") or []
    mesh_joints: dict[int, int] = {}
    for node in doc.get("nodes") or []:
        m_idx = node.get("mesh")
        s_idx = node.get("skin")
        if isinstance(m_idx, int) and isinstance(s_idx, int) and 0 <= s_idx < len(skins):
            jc = len(skins[s_idx].get("joints") or [])
            mesh_joints[m_idx] = min(mesh_joints.get(m_idx, jc), jc)
    return mesh_joints


def validate_primitive_skinning(
    doc: dict[str, Any],
    buffers: list[bytes],
    mesh_joint_counts: dict[int, int],
) -> None:
    """Validate JOINTS_0 (non-negative, in-bounds) and WEIGHTS_0 (normalized)."""
    skins = doc.get("skins") or []
    default_joint_count = len(skins[0]["joints"]) if len(skins) == 1 else (
        min((len(s["joints"]) for s in skins), default=0)
    )

    for m_idx, mesh in enumerate(doc.get("meshes") or []):
        for p_idx, prim in enumerate(mesh.get("primitives") or []):
            attrs = prim.get("attributes") or {}
            has_joints = "JOINTS_0" in attrs
            has_weights = "WEIGHTS_0" in attrs
            if not (has_joints or has_weights):
                continue
            if not (has_joints and has_weights):
                raise SkinnedValidationError(
                    f"mesh {m_idx} prim {p_idx}: JOINTS_0 and WEIGHTS_0 must both be present"
                )

            max_joints = mesh_joint_counts.get(m_idx, default_joint_count)
            if max_joints <= 0:
                raise SkinnedValidationError(
                    f"mesh {m_idx} prim {p_idx}: skinned primitive has no associated skin"
                )

            joints_data, j_acc = read_accessor(doc, buffers, attrs["JOINTS_0"])
            weights_data, w_acc = read_accessor(doc, buffers, attrs["WEIGHTS_0"])
            if j_acc.get("type") != "VEC4":
                raise SkinnedValidationError(f"mesh {m_idx} prim {p_idx}: JOINTS_0 must be VEC4")
            if w_acc.get("type") != "VEC4":
                raise SkinnedValidationError(f"mesh {m_idx} prim {p_idx}: WEIGHTS_0 must be VEC4")
            if len(joints_data) != len(weights_data):
                raise SkinnedValidationError(
                    f"mesh {m_idx} prim {p_idx}: JOINTS_0 count ({len(joints_data)}) != WEIGHTS_0 count ({len(weights_data)})"
                )
            if "POSITION" in attrs:
                _, pos_acc = read_accessor(doc, buffers, attrs["POSITION"])
                if pos_acc.get("count") != len(joints_data):
                    raise SkinnedValidationError(
                        f"mesh {m_idx} prim {p_idx}: skinning attribute count mismatch with POSITION"
                    )

            if j_acc.get("componentType") in (5120, 5122):
                raise SkinnedValidationError(f"mesh {m_idx} prim {p_idx}: JOINTS_0 cannot use signed componentType")

            w_comp = w_acc.get("componentType")
            tol = 2e-2 if w_comp in (5121, 5123) else 1e-3

            for v_idx, (j_tuple, w_tuple) in enumerate(zip(joints_data, weights_data)):
                for jv in j_tuple:
                    if not math.isfinite(jv) or jv < 0 or int(jv) != jv or int(jv) >= max_joints:
                        raise SkinnedValidationError(
                            f"mesh {m_idx} prim {p_idx} vert {v_idx}: invalid joint index {jv!r} (max {max_joints})"
                        )
                for wv in w_tuple:
                    if not math.isfinite(wv) or wv < 0.0:
                        raise SkinnedValidationError(
                            f"mesh {m_idx} prim {p_idx} vert {v_idx}: invalid weight {wv!r}"
                        )
                w_sum = sum(w_tuple)
                if abs(w_sum - 1.0) > tol:
                    raise SkinnedValidationError(
                        f"mesh {m_idx} prim {p_idx} vert {v_idx}: unnormalized WEIGHTS_0 sum {w_sum:.6f}"
                    )


def validate_animations(doc: dict[str, Any], buffers: list[bytes]) -> list[dict[str, Any]]:
    """Validate glTF animation channels, samplers, and time/output counts."""
    nodes = doc.get("nodes") or []
    meshes = doc.get("meshes") or []
    out_anims: list[dict[str, Any]] = []

    for a_idx, anim in enumerate(doc.get("animations") or []):
        name = str(anim.get("name") or f"anim_{a_idx}")
        samplers = anim.get("samplers") or []
        channels = anim.get("channels") or []
        sampler_paths: dict[int, set[str]] = {}
        sampler_target_counts: dict[int, int] = {}

        for c_idx, ch in enumerate(channels):
            s_idx = ch.get("sampler")
            if not isinstance(s_idx, int) or s_idx < 0 or s_idx >= len(samplers):
                raise SkinnedValidationError(f"anim '{name}' channel {c_idx}: invalid sampler index {s_idx!r}")
            target = ch.get("target") or {}
            t_path = target.get("path")
            if t_path not in ("translation", "rotation", "scale", "weights"):
                raise SkinnedValidationError(f"anim '{name}' channel {c_idx}: invalid target path {t_path!r}")
            t_node = target.get("node")
            if t_node is not None:
                if not isinstance(t_node, int) or t_node < 0 or t_node >= len(nodes):
                    raise SkinnedValidationError(f"anim '{name}' channel {c_idx}: invalid target node {t_node!r}")
                if t_path == "weights":
                    m_idx = nodes[t_node].get("mesh")
                    if isinstance(m_idx, int) and 0 <= m_idx < len(meshes):
                        w_len = len(meshes[m_idx].get("weights") or [])
                        if w_len > 0:
                            sampler_target_counts[s_idx] = w_len
            sampler_paths.setdefault(s_idx, set()).add(t_path)

        max_duration = 0.0
        max_frames = 0
        for s_idx, sampler in enumerate(samplers):
            interp = sampler.get("interpolation", "LINEAR")
            if interp not in ("LINEAR", "STEP", "CUBICSPLINE"):
                raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: unsupported interpolation {interp!r}")

            times, in_acc = read_accessor(doc, buffers, sampler.get("input"))
            outputs, out_acc = read_accessor(doc, buffers, sampler.get("output"))
            if in_acc.get("type") != "SCALAR" or in_acc.get("componentType") != 5126:
                raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: input must be SCALAR FLOAT")
            if len(times) == 0:
                raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: input time accessor is empty")

            prev_t = -math.inf
            for t_tuple in times:
                t_val = t_tuple[0]
                if not math.isfinite(t_val):
                    raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: non-finite timestamp")
                if t_val < prev_t:
                    raise SkinnedValidationError(
                        f"anim '{name}' sampler {s_idx}: timestamps are not monotonically non-decreasing"
                    )
                prev_t = t_val

            for out_tuple in outputs:
                if not all(math.isfinite(v) for v in out_tuple):
                    raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: non-finite output value")

            mult = 3 if interp == "CUBICSPLINE" else 1
            morph_count = sampler_target_counts.get(s_idx, 1)
            expected_out = len(times) * mult * morph_count
            if len(outputs) != expected_out:
                raise SkinnedValidationError(
                    f"anim '{name}' sampler {s_idx}: output count {len(outputs)} != expected {expected_out} "
                    f"(input={len(times)}, interp={interp})"
                )

            paths = sampler_paths.get(s_idx, set())
            out_type = out_acc.get("type")
            if "rotation" in paths and out_type != "VEC4":
                raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: rotation output must be VEC4")
            if ("translation" in paths or "scale" in paths) and out_type != "VEC3":
                raise SkinnedValidationError(f"anim '{name}' sampler {s_idx}: translation/scale output must be VEC3")

            dur = max(0.0, times[-1][0] - times[0][0]) if len(times) > 1 else max(0.0, times[0][0])
            max_duration = max(max_duration, dur)
            max_frames = max(max_frames, len(times))

        fps = DEFAULT_FPS
        if max_frames > 1 and max_duration > 0.0:
            est = (max_frames - 1) / max_duration
            if abs(est - round(est)) < 0.05 and est >= 1.0:
                fps = float(round(est))
        out_anims.append({
            "name": name,
            "frame_count": max_frames,
            "duration": round(max_duration, 6),
            "fps": fps,
            "channel_count": len(channels),
            "sampler_count": len(samplers),
        })
    return out_anims


def validate_gltf_skinned(path: str) -> dict[str, Any]:
    """Load and validate a skinned glTF/glb file."""
    doc, buffers = load_gltf_or_glb(path)
    validate_node_hierarchy(doc)
    skins = validate_skins(doc, buffers)
    mesh_joint_counts = _resolve_mesh_skin_joint_counts(doc)
    validate_primitive_skinning(doc, buffers, mesh_joint_counts)
    anims = validate_animations(doc, buffers)
    return {
        "node_count": len(doc.get("nodes") or []),
        "skins": skins,
        "animations": anims,
        "is_skinned": bool(skins or anims),
    }


def _collect_staged_models(staging_dir: str, manifest: dict[str, Any], placement: dict[str, Any]) -> list[dict[str, Any]]:
    """Collect candidate model records from manifest, placement, and models/ dir."""
    by_gltf: dict[str, dict[str, Any]] = {}

    for rec in manifest.get("models") or []:
        gltf = rec.get("gltf")
        if isinstance(gltf, str) and gltf:
            by_gltf[gltf] = dict(rec)

    for entry in placement.get("entries") or []:
        gltf = entry.get("model")
        if not isinstance(gltf, str) or not gltf:
            continue
        cur = by_gltf.setdefault(gltf, {"gltf": gltf})
        if entry.get("asset") and not cur.get("tag_path"):
            cur["tag_path"] = entry["asset"]
        if entry.get("skeletal"):
            cur["skeletal"] = True
        if isinstance(entry.get("animation_graph"), dict) and not cur.get("animation_graph"):
            cur["animation_graph"] = entry["animation_graph"]

    models_dir = os.path.join(staging_dir, "models")
    if os.path.isdir(models_dir):
        for fname in sorted(os.listdir(models_dir)):
            if fname.lower().endswith((".gltf", ".glb")):
                rel = f"models/{fname}"
                by_gltf.setdefault(rel, {"gltf": rel})

    return [by_gltf[k] for k in sorted(by_gltf.keys())]


def _match_animation_graph(
    rec: dict[str, Any],
    gltf_anims: list[dict[str, Any]],
    graphs: list[dict[str, Any]],
) -> dict[str, Any] | None:
    """Match a staged model record to its manifest animation_graph summary."""
    embedded = rec.get("animation_graph")
    if isinstance(embedded, dict) and embedded.get("clips"):
        return embedded

    tag_path = str(rec.get("tag_path") or "").lower()
    if tag_path:
        tag_stem = tag_path.replace("\\", "/").rsplit("/", 1)[-1]
        for g in graphs:
            gt = str(g.get("tag_path") or "").lower()
            g_stem = gt.replace("\\", "/").rsplit("/", 1)[-1]
            if gt == tag_path or (tag_stem and g_stem == tag_stem):
                return g

    anim_names = {a["name"] for a in gltf_anims}
    if anim_names:
        best: dict[str, Any] | None = None
        best_hits = 0
        for g in graphs:
            clip_names = {c.get("name") for c in (g.get("clips") or []) if isinstance(c, dict)}
            hits = len(anim_names & clip_names)
            if hits > best_hits:
                best_hits = hits
                best = g
        if best is not None:
            return best

    if isinstance(embedded, dict):
        return embedded
    return None


def _build_clip_plans(
    stem: str,
    ue_folder: str,
    gltf_anims: list[dict[str, Any]],
    graph: dict[str, Any] | None,
) -> list[ClipPlan]:
    """Merge glTF animation tracks with manifest animation_graph clips & frame events."""
    graph_clips_by_name: dict[str, dict[str, Any]] = {}
    graph_clips_order: list[dict[str, Any]] = []
    for c in (graph.get("clips") or []) if isinstance(graph, dict) else []:
        if isinstance(c, dict) and c.get("name"):
            graph_clips_by_name[str(c["name"])] = c
            graph_clips_order.append(c)

    used_slugs: set[str] = set()
    seen_names: set[str] = set()
    plans: list[ClipPlan] = []

    def unique_slug(raw_name: str) -> str:
        base = sanitize_ue_name(raw_name, "clip")
        cand = base
        idx = 2
        while cand in used_slugs:
            cand = f"{base}_{idx}"
            idx += 1
        used_slugs.add(cand)
        return cand

    for ga in gltf_anims:
        name = ga["name"]
        seen_names.add(name)
        meta = graph_clips_by_name.get(name)
        fps = float(meta.get("fps") or ga.get("fps") or DEFAULT_FPS) if meta else float(ga.get("fps") or DEFAULT_FPS)
        if not math.isfinite(fps) or fps <= 0.0:
            fps = DEFAULT_FPS
        frame_count = int(meta.get("frame_count") or ga.get("frame_count") or 0) if meta else int(ga.get("frame_count") or 0)
        duration = float(ga.get("duration") or 0.0)
        if duration <= 0.0 and frame_count > 1:
            duration = round((frame_count - 1) / fps, 6)
        slug = unique_slug(name)
        ue_leaf = f"AS_{stem}_{slug}"
        events = [normalize_frame_event(ev, fps) for ev in ((meta or {}).get("events") or [])]
        plans.append(
            ClipPlan(
                name=name,
                slug=slug,
                ue_asset=f"{ue_folder}/{ue_leaf}.{ue_leaf}",
                duration=round(duration, 6),
                fps=fps,
                frame_count=frame_count,
                loop=infer_clip_loop(name, meta),
                anim_type=int((meta or {}).get("anim_type", 0)),
                events=events,
            )
        )

    # Preserve manifest-only clips (e.g. metadata/events when glTF omitted empty tracks).
    for meta in graph_clips_order:
        name = str(meta["name"])
        if name in seen_names:
            continue
        fps = float(meta.get("fps") or DEFAULT_FPS)
        if not math.isfinite(fps) or fps <= 0.0:
            fps = DEFAULT_FPS
        frame_count = int(meta.get("frame_count") or 0)
        duration = round((frame_count - 1) / fps, 6) if frame_count > 1 else (round(1.0 / fps, 6) if frame_count == 1 else 0.0)
        slug = unique_slug(name)
        ue_leaf = f"AS_{stem}_{slug}"
        events = [normalize_frame_event(ev, fps) for ev in (meta.get("events") or [])]
        plans.append(
            ClipPlan(
                name=name,
                slug=slug,
                ue_asset=f"{ue_folder}/{ue_leaf}.{ue_leaf}",
                duration=duration,
                fps=fps,
                frame_count=frame_count,
                loop=infer_clip_loop(name, meta),
                anim_type=int(meta.get("anim_type", 0)),
                events=events,
            )
        )

    return plans


def build_skinned_plan(staging_dir: str, code: str | None = None) -> dict[str, Any]:
    """Parse staged manifest.json + glTF/glb files and build normalized SkinnedAssetPlan manifest."""
    staging_abs = os.path.abspath(staging_dir)
    manifest_path = os.path.join(staging_abs, "manifest.json")
    if not os.path.isfile(manifest_path):
        raise FileNotFoundError(f"missing manifest.json in staging directory: {staging_abs}")
    with open(manifest_path, "r", encoding="utf-8") as f:
        manifest = json.load(f)

    placement_path = os.path.join(staging_abs, "placement.json")
    placement: dict[str, Any] = {}
    if os.path.isfile(placement_path):
        with open(placement_path, "r", encoding="utf-8") as f:
            placement = json.load(f)

    map_code = sanitize_code(code or manifest.get("map_name") or "MAP")
    ue_root = f"/Game/MJOLNIR/Maps/{map_code}/Anims"
    graphs = [g for g in (manifest.get("animation_graphs") or []) if isinstance(g, dict)]
    candidates = _collect_staged_models(staging_abs, manifest, placement)

    assets: list[SkinnedAssetPlan] = []
    used_stems: set[str] = set()

    for rec in candidates:
        rel = rec["gltf"]
        full_path = os.path.join(staging_abs, rel)
        if not os.path.isfile(full_path):
            if rec.get("skeletal"):
                raise FileNotFoundError(f"missing staged skeletal model: {full_path}")
            continue

        info = validate_gltf_skinned(full_path)
        marked_skeletal = bool(rec.get("skeletal"))
        if not info["is_skinned"] and not marked_skeletal:
            continue

        raw_stem = os.path.splitext(os.path.basename(rel))[0]
        base_stem = sanitize_ue_name(raw_stem, "SkinnedAsset")
        stem = base_stem
        idx = 2
        while stem in used_stems:
            stem = f"{base_stem}_{idx}"
            idx += 1
        used_stems.add(stem)

        ue_folder = f"{ue_root}/{stem}"
        sk_leaf = f"SK_{stem}"
        skel_leaf = f"SKEL_{stem}"
        graph = _match_animation_graph(rec, info["animations"], graphs)
        clips = _build_clip_plans(stem, ue_folder, info["animations"], graph)

        joint_count = info["skins"][0]["joint_count"] if info["skins"] else int((graph or {}).get("node_count") or 0)
        assets.append(
            SkinnedAssetPlan(
                gltf=rel,
                gltf_abs_path=full_path,
                stem=stem,
                ue_folder=ue_folder,
                skeletal_mesh=f"{ue_folder}/{sk_leaf}.{sk_leaf}",
                skeleton=f"{ue_folder}/{skel_leaf}.{skel_leaf}",
                tag_path=str(rec.get("tag_path") or ""),
                animation_graph_tag=str((graph or {}).get("tag_path") or ""),
                joint_count=joint_count,
                has_rigid_node_skin=bool(rec.get("has_rigid_node_skin") or (graph or {}).get("has_rigid_node_skin")),
                has_per_mesh_node_map=bool((graph or {}).get("has_per_mesh_node_map")),
                clips=clips,
            )
        )

    return {
        "schema_version": 1,
        "code": map_code,
        "ue_root": ue_root,
        "game": str(manifest.get("game") or ""),
        "map_name": str(manifest.get("map_name") or ""),
        "assets": [a.to_dict() for a in assets],
    }


def write_skinned_manifest(plan: dict[str, Any], out_path: str) -> str:
    """Write normalized skinned_anims.json with LF line endings."""
    out_abs = os.path.abspath(out_path)
    os.makedirs(os.path.dirname(out_abs), exist_ok=True)
    text = json.dumps(plan, indent=2) + "\n"
    with open(out_abs, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    return out_abs


def _ensure_chunk_label(ue: Any, ue_root: str, code: str, chunk: int | None) -> None:
    if chunk is None:
        return
    eal = ue.EditorAssetLibrary
    tools = ue.AssetToolsHelpers.get_asset_tools()
    label_name = f"PAL_{code}_Anims"
    label_path = f"{ue_root}/{label_name}"
    if eal.does_asset_exist(label_path):
        eal.delete_asset(label_path)
    label = tools.create_asset(label_name, ue_root, ue.PrimaryAssetLabel, ue.DataAssetFactory())
    rules = label.get_editor_property("rules")
    rules.set_editor_property("chunk_id", int(chunk))
    rules.set_editor_property("priority", 10)
    rules.set_editor_property("apply_recursively", True)
    rules.set_editor_property("cook_rule", ue.PrimaryAssetCookRule.ALWAYS_COOK)
    label.set_editor_property("rules", rules)
    label.set_editor_property("label_assets_in_my_directory", True)
    eal.save_loaded_asset(label)


def cook_skinned_assets(
    plan: dict[str, Any],
    staging_dir: str | None = None,
    chunk: int | None = None,
    replace_existing: bool = True,
    unreal_module: Any = None,
) -> dict[str, Any]:
    """UE 5.5 Editor mode: import and save USkeletalMesh, USkeleton, and UAnimSequence assets."""
    ue = unreal_module if unreal_module is not None else unreal
    if ue is None:
        raise RuntimeError("cook_skinned_assets requires UE 5.5 Editor Python (`unreal` module)")

    eal = ue.EditorAssetLibrary
    tools = ue.AssetToolsHelpers.get_asset_tools()
    ue_root = plan["ue_root"]
    _ensure_chunk_label(ue, ue_root, plan["code"], chunk)

    cooked_meshes: list[str] = []
    cooked_skeletons: list[str] = []
    cooked_anims: list[str] = []

    for asset in plan.get("assets") or []:
        folder = asset["ue_folder"]
        stem = asset["stem"]
        sk_name = f"SK_{stem}"
        skel_name = f"SKEL_{stem}"
        gltf_path = asset["gltf"]
        if staging_dir and not os.path.isabs(gltf_path):
            gltf_path = os.path.join(os.path.abspath(staging_dir), gltf_path)

        if replace_existing and eal.does_directory_exist(folder):
            eal.delete_directory(folder)

        task = ue.AssetImportTask()
        task.set_editor_property("filename", gltf_path)
        task.set_editor_property("destination_path", folder)
        task.set_editor_property("destination_name", sk_name)
        task.set_editor_property("automated", True)
        task.set_editor_property("replace_existing", bool(replace_existing))
        task.set_editor_property("save", False)
        tools.import_asset_tasks([task])

        mesh_pkg = f"{folder}/{sk_name}"
        mesh = eal.load_asset(mesh_pkg)
        if mesh is None or not isinstance(mesh, ue.SkeletalMesh):
            raise RuntimeError(f"{mesh_pkg} did not import as a SkeletalMesh")

        mesh.set_editor_property("physics_asset", None)
        if hasattr(ue, "SkeletalMeshEditorSubsystem"):
            try:
                sub = ue.get_editor_subsystem(ue.SkeletalMeshEditorSubsystem)
                build = sub.get_lod_build_settings(mesh, 0)
                build.set_editor_property("recompute_normals", False)
                build.set_editor_property("recompute_tangents", False)
                sub.set_lod_build_settings(mesh, 0, build)
            except Exception:
                pass

        # Rename skeleton cleanly and re-save mesh afterward so skeleton reference persists.
        default_skel = f"{folder}/{sk_name}_Skeleton"
        target_skel = f"{folder}/{skel_name}"
        if eal.does_asset_exist(default_skel) and default_skel != target_skel:
            eal.rename_asset(default_skel, target_skel)
        if not eal.save_loaded_asset(mesh, False):
            raise RuntimeError(f"failed to save SkeletalMesh {mesh_pkg}")
        if eal.does_asset_exist(target_skel):
            eal.save_asset(target_skel, False)
            cooked_skeletons.append(target_skel)
        cooked_meshes.append(mesh_pkg)

        # Match imported UAnimSequence assets to planned clips, rename, and save.
        imported_anims: list[tuple[str, Any]] = []
        for obj_path in eal.list_assets(folder, recursive=True):
            pkg = obj_path.split(".")[0]
            loaded = eal.load_asset(pkg)
            if loaded is not None and isinstance(loaded, ue.AnimSequence):
                imported_anims.append((pkg, loaded))

        clips = asset.get("clips") or []
        by_leaf = {pkg.rsplit("/", 1)[-1].lower(): (pkg, obj) for pkg, obj in imported_anims}
        used_pkgs: set[str] = set()
        for idx, clip in enumerate(clips):
            target_pkg = clip["ue_asset"].split(".")[0]
            target_leaf = target_pkg.rsplit("/", 1)[-1]
            match = by_leaf.get(clip["slug"].lower()) or by_leaf.get(clip["name"].lower()) or by_leaf.get(target_leaf.lower())
            if match is None and idx < len(imported_anims):
                cand_pkg, cand_obj = imported_anims[idx]
                if cand_pkg not in used_pkgs:
                    match = (cand_pkg, cand_obj)
            if match is None:
                continue
            src_pkg, anim_obj = match
            used_pkgs.add(src_pkg)
            if src_pkg != target_pkg:
                eal.rename_asset(src_pkg, target_pkg)
                anim_obj = eal.load_asset(target_pkg) or anim_obj
            if anim_obj is not None:
                eal.save_loaded_asset(anim_obj, False)
            cooked_anims.append(target_pkg)

    return {
        "ue_root": ue_root,
        "cooked_meshes": cooked_meshes,
        "cooked_skeletons": cooked_skeletons,
        "cooked_anims": cooked_anims,
    }


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    ap = argparse.ArgumentParser(description="Validate and cook staged skinned glTF models and animations.")
    ap.add_argument("--staging", required=True, help="Staging directory containing manifest.json and models/")
    ap.add_argument("--code", default=None, help="Map code for /Game/MJOLNIR/Maps/<CODE>/Anims")
    ap.add_argument("--out", default=None, help="Output skinned_anims.json path (default: <staging>/skinned_anims.json)")
    ap.add_argument("--cook", action="store_true", help="Import and cook SkeletalMesh/Skeleton/AnimSequence in UE 5.5 Editor")
    ap.add_argument("--chunk", type=int, default=None, help="Optional chunk ID for PrimaryAssetLabel")
    return ap.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    plan = build_skinned_plan(args.staging, code=args.code)
    out_path = args.out or os.path.join(os.path.abspath(args.staging), "skinned_anims.json")
    write_skinned_manifest(plan, out_path)
    if args.cook:
        cook_skinned_assets(plan, staging_dir=args.staging, chunk=args.chunk)
    return 0


if __name__ == "__main__":
    sys.exit(main())
