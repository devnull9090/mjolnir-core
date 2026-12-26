"""Shared sound levels and one-shot settings for Halo 2 conversions."""
import os


# The game mixes its own sound louder than the tag gains in Unreal.
# Classic ambient classes are 3 dB louder than the table older stages
# used. Apply the same compensation to ambient loops and one-shots.
def sound_lift(manifest):
    classic = manifest.get("source") == "halo2_mcc" and manifest.get("class_tables")
    return 10 ** ((7.0 if classic else 10.0) / 20)


def resolve_sound_entry(sounds, sid):
    """Read a staged ID or a normalized tag path, then try the leaf."""
    if not sid or sid in sounds:
        return sounds.get(sid) or {}
    path = str(sid).replace("/", "\\").lower().strip("\\")
    leaf = path.rsplit("\\", 1)[-1]
    fallback = None
    for key, entry in sounds.items():
        name = key.replace("/", "\\").lower().strip("\\")
        if name == path:
            return entry
        if fallback is None and name.rsplit("\\", 1)[-1] == leaf:
            fallback = entry
    return fallback or {}


def event_group(manifest, ids, root, stem=None, *, door=False):
    """Keep paths and the old gain for older loaders. A prop can name
    several sounds with different ranges. Each selected wave needs the
    settings of its own sound, even if another source has no files.
    """
    paths, playback = [], []
    for sid in ids:
        snd = resolve_sound_entry(manifest.get("sounds", {}), sid)
        for file in snd.get("files") or []:
            name = stem(file) if stem else os.path.splitext(file)[0]
            if not name:
                continue
            paths.append(f"{root}/{name}.{name}")
            gain = snd.get("gain", 1.0)
            if manifest.get("source") == "halo2_mcc":
                near = max(0.0, snd.get("min_distance", 1.0))
                far = snd.get("max_distance", 20.0)
                playback.append({"gain": round(gain * sound_lift(manifest), 6),
                                 "pitch": snd.get("pitch", 1.0),
                                 "inner": round(near * 304.8, 1),
                                 "falloff": round(max(far - near, 0.1) * 304.8, 1)})
    if not paths:
        return None
    group = {"paths": paths, "gain": round(gain, 3)}
    if door:
        group["source"] = ids[0]
    if playback:
        group["playback"] = playback[:1] if all(p == playback[0] for p in playback) else playback
    return group


def prop_waves(manifest, ids, code):
    return event_group(manifest, ids, f"/Game/MJOLNIR/Maps/{code}/Sounds")
