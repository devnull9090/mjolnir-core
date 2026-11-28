"""Generate Pelican Warfare's voice lines with ElevenLabs TTS.

  D:/hce-voice/envs/qwen3/Scripts/python.exe tools/voice/say_elevenlabs.py \
      --out D:/hce-voice/game/warfare-elevenlabs \
      --raw D:/hce-voice/takes/elevenlabs

Reads ELEVENLABS_API_KEY from the environment or a gitignored .env file at the
repository root (never printed or logged). Calls ElevenLabs' text-to-speech API
at 48 kHz uncompressed 16-bit PCM (pcm_48000), maps warfare_lines.txt's
delivery cues into Eleven v4 inline audio tags, trims silence, levels speech
(-18 dBFS calm, -14 dBFS shouted, peak <= -1 dBFS, 5 ms edge fades), and writes
<prefix>_<name>.wav beside manifest.tsv (ready for voice_catalog.py and
build_warfare_voice.py).

Voices are original ElevenLabs professional library voices — no recordings of
game performers are used.
"""
import argparse
import json
import os
import re
import sys
import time

import numpy as np
import requests
import soundfile as sf

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
DEFAULT_LINES = os.path.join(HERE, "warfare_lines.txt")

DEFAULT_VOICES = {
    "ai": "dmWfLQZJq7wNPv9WmtiM",
    "announcer": "laTmoAT4stwoPzthxjZT",
}
PREFIXES = {
    "ai": "cortana",
    "announcer": "announcer",
}

# Delivery column from warfare_lines.txt -> (Eleven v4 audio tag, stability).
AI_DELIVERY = {
    "urgent, speaking quickly.": ("[urgent, fast]", 0.40),
    "shouting urgently at the top of her voice, alarmed.": ("[shouting, alarmed]", 0.35),
    "dry and wry, mildly exasperated.": ("[dry, wry]", 0.45),
    "urgent and focused.": ("[urgent, focused]", 0.42),
    "urgent, alarmed, speaking quickly.": ("[urgent, alarmed]", 0.38),
    "dry and wry, warm.": ("[warm, wry]", 0.48),
    "grim and urgent.": ("[grim, urgent]", 0.42),
}

# Announcer lines have no delivery column in warfare_lines.txt; give each group
# matching arena-announcer weight on Eleven v4.
ANNOUNCER_TAGS = (
    (re.compile(r"^title_"), "[dramatic, booming]", 0.42),
    (re.compile(r"^zones_open_"), "[commanding, dramatic]", 0.42),
    (re.compile(r"^victory_"), "[dramatic, triumphant]", 0.42),
    (re.compile(r"^defeat_"), "[deep, grim]", 0.45),
    (re.compile(r"^zone_contested_"), "[dramatic, urgent]", 0.42),
    (re.compile(r"^zone_secured_"), "[deep, commanding]", 0.46),
    (re.compile(r"^zone_(lost|enemy)_"), "[deep, serious]", 0.46),
)

SUPPORTED_RATES = {
    16000: "pcm_16000",
    22050: "pcm_22050",
    24000: "pcm_24000",
    44100: "pcm_44100",
    48000: "pcm_48000",
}


def load_api_key():
    key = os.environ.get("ELEVENLABS_API_KEY", "").strip()
    if key:
        return key
    for candidate in (os.path.join(os.getcwd(), ".env"), os.path.join(REPO_ROOT, ".env")):
        if not os.path.isfile(candidate):
            continue
        with open(candidate, encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                k, v = line.split("=", 1)
                if k.strip() == "ELEVENLABS_API_KEY":
                    v = v.strip().strip('"').strip("'")
                    if v:
                        return v
    raise SystemExit("ELEVENLABS_API_KEY not found in environment or .env")


def read_lines(path, voice_filter=None):
    rows = []
    with open(path, encoding="utf-8") as f:
        for raw in f:
            if raw.startswith("#") or not raw.strip():
                continue
            cols = raw.rstrip("\r\n").split("\t")
            voice, name, text = cols[0], cols[1], cols[2]
            delivery = cols[3] if len(cols) > 3 else ""
            if voice_filter and voice != voice_filter:
                continue
            rows.append((voice, name, text, delivery))
    return rows


def delivery_plan(voice, name, delivery, use_tags=True):
    """Return (tag, stability, similarity_boost, is_shout) for one line."""
    shout = "shout" in delivery.lower()
    if voice == "ai":
        tag, stability = AI_DELIVERY.get(delivery.strip().lower(), ("", 0.50))
        return (tag if use_tags else ""), stability, 0.75, shout
    for pat, tag, stability in ANNOUNCER_TAGS:
        if pat.match(name):
            return (tag if use_tags else ""), stability, 0.76, False
    return ("[deep, commanding]" if use_tags else ""), 0.45, 0.76, False


def speech_span(audio, rate, floor_db=-45.0):
    """First and last sample of speech: 10 ms frames within floor_db of the peak frame."""
    hop = max(1, rate // 100)
    frames = audio[: len(audio) // hop * hop].reshape(-1, hop)
    energy = 20 * np.log10(np.sqrt((frames ** 2).mean(axis=1)) + 1e-9)
    loud = np.nonzero(energy > energy.max() + floor_db)[0]
    if len(loud) == 0:
        return 0, len(audio)
    return int(loud[0] * hop), min(len(audio), int((loud[-1] + 1) * hop))


def finish(audio, rate, shout):
    """Trim silence (60 ms pad) and level speech (-18 dBFS calm, -14 dBFS shouted, peak <= -1 dBFS)."""
    audio = audio.astype(np.float32, copy=True)
    start, end = speech_span(audio, rate)
    pad = int(0.06 * rate)
    audio = audio[max(0, start - pad): min(len(audio), end + pad)]
    hop = max(1, rate // 100)
    frames = audio[: len(audio) // hop * hop].reshape(-1, hop)
    rms = np.sqrt((frames ** 2).mean(axis=1))
    voiced = rms[rms > rms.max() * 0.1]
    level = 20 * np.log10(np.sqrt((voiced ** 2).mean()) + 1e-9) if len(voiced) else -99.0
    audio = audio * (10 ** (((-14.0 if shout else -18.0) - level) / 20))
    peak = float(np.abs(audio).max())
    cap = 10 ** (-1.0 / 20)
    if peak > cap:
        audio = audio * (cap / peak)
    fade = min(len(audio) // 2, int(0.005 * rate))
    if fade:
        ramp = np.linspace(0.0, 1.0, fade, dtype=np.float32)
        audio[:fade] *= ramp
        audio[-fade:] *= ramp[::-1]
    return audio


def synthesize(session, api_key, voice_id, text, model_id, output_format, stability, similarity, seed, retries=4):
    url = f"https://api.elevenlabs.io/v1/text-to-speech/{voice_id}"
    headers = {"xi-api-key": api_key, "Content-Type": "application/json"}
    payload = {
        "text": text,
        "model_id": model_id,
        "voice_settings": {
            "stability": stability,
            "similarity_boost": similarity,
        },
    }
    if seed is not None:
        payload["seed"] = int(seed)
    for attempt in range(retries):
        resp = session.post(url, params={"output_format": output_format}, headers=headers, json=payload, timeout=90)
        if resp.status_code == 200:
            if len(resp.content) % 2 != 0:
                raise RuntimeError(f"Odd PCM byte length ({len(resp.content)})")
            return np.frombuffer(resp.content, dtype="<i2").astype(np.float32) / 32768.0
        if resp.status_code in (429, 500, 502, 503, 504) and attempt + 1 < retries:
            wait = 2.0 * (attempt + 1)
            print(f"  HTTP {resp.status_code}, retrying in {wait:.0f}s...", file=sys.stderr)
            time.sleep(wait)
            continue
        raise RuntimeError(f"ElevenLabs TTS failed (HTTP {resp.status_code}): {resp.text[:300]}")
    raise RuntimeError("ElevenLabs TTS failed after retries")


def update_manifest(out_dir, updates):
    path = os.path.join(out_dir, "manifest.tsv")
    rows = {}
    if os.path.isfile(path):
        with open(path, encoding="utf-8") as f:
            for line in f.read().splitlines()[1:]:
                if not line.strip():
                    continue
                wave = line.split("\t", 1)[0]
                rows[wave] = line
    for wave, seconds, text in updates:
        rows[wave] = f"{wave}\t{seconds:.2f}\t{text}"
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write("wave\tseconds\ttext\n" + "".join(rows[k] + "\n" for k in sorted(rows)))


def main():
    ap = argparse.ArgumentParser(description="Render Pelican Warfare voice lines with ElevenLabs.")
    ap.add_argument("--out", required=True, help="Final trimmed/levelled WAV directory (for build_warfare_voice.py)")
    ap.add_argument("--raw", help="Optional directory for raw untrimmed ElevenLabs takes")
    ap.add_argument("--lines", default=DEFAULT_LINES, help="voice<TAB>name<TAB>text[<TAB>delivery] file")
    ap.add_argument("--voice", choices=("ai", "announcer"), help="Render only one voice role")
    ap.add_argument("--only", nargs="*", help="Render only these line names (or full wave names)")
    ap.add_argument("--ai-voice", default=DEFAULT_VOICES["ai"], help="ElevenLabs voice ID for the AI companion")
    ap.add_argument("--announcer-voice", default=DEFAULT_VOICES["announcer"], help="ElevenLabs voice ID for the announcer")
    ap.add_argument("--model", default="eleven_v4", help="ElevenLabs model_id (default: eleven_v4)")
    ap.add_argument("--rate", type=int, default=48000, choices=sorted(SUPPORTED_RATES), help="PCM sample rate")
    ap.add_argument("--seed", type=int, default=100, help="Base seed for reproducible takes")
    ap.add_argument("--no-tags", action="store_true", help="Do not prepend Eleven v4 inline audio tags")
    ap.add_argument("--skip-existing", action="store_true", help="Skip waves that already exist in --out")
    a = ap.parse_args()

    api_key = load_api_key()
    voice_ids = {"ai": a.ai_voice, "announcer": a.announcer_voice}
    output_format = SUPPORTED_RATES[a.rate]
    use_tags = not a.no_tags and a.model.startswith(("eleven_v3", "eleven_v4"))

    rows = read_lines(a.lines, a.voice)
    if a.only:
        wanted = set(a.only)
        rows = [r for r in rows if r[1] in wanted or f"{PREFIXES[r[0]]}_{r[1]}" in wanted]
    if not rows:
        raise SystemExit("No matching lines to render.")

    os.makedirs(a.out, exist_ok=True)
    if a.raw:
        os.makedirs(a.raw, exist_ok=True)

    session = requests.Session()
    manifest_updates = []
    meta_entries = {}
    meta_path = os.path.join(a.out, "elevenlabs_meta.json")
    if os.path.isfile(meta_path):
        try:
            meta_entries = json.load(open(meta_path, encoding="utf-8")).get("lines", {})
        except Exception:
            meta_entries = {}

    started = time.perf_counter()
    for idx, (voice, name, text, delivery) in enumerate(rows):
        wave = f"{PREFIXES[voice]}_{name}"
        final_path = os.path.join(a.out, wave + ".wav")
        if a.skip_existing and os.path.isfile(final_path):
            info = sf.info(final_path)
            manifest_updates.append((wave, info.duration, text))
            print(f"[{idx + 1}/{len(rows)}] {wave}: skipped ({info.duration:.2f}s)")
            continue

        tag, stability, similarity, shout = delivery_plan(voice, name, delivery, use_tags=use_tags)
        prompt_text = f"{tag} {text}".strip() if tag else text
        seed = a.seed + idx
        t0 = time.perf_counter()
        raw_audio = synthesize(
            session, api_key, voice_ids[voice], prompt_text, a.model, output_format, stability, similarity, seed
        )
        if a.raw:
            sf.write(os.path.join(a.raw, wave + ".wav"), raw_audio, a.rate, subtype="PCM_16")
        final_audio = finish(raw_audio, a.rate, shout)
        sf.write(final_path, final_audio, a.rate, subtype="PCM_16")
        dur = len(final_audio) / a.rate
        manifest_updates.append((wave, dur, text))
        meta_entries[wave] = {
            "voice": voice,
            "voice_id": voice_ids[voice],
            "model": a.model,
            "rate": a.rate,
            "seed": seed,
            "prompt": prompt_text,
            "text": text,
            "stability": stability,
            "similarity_boost": similarity,
            "shout": shout,
            "raw_seconds": round(len(raw_audio) / a.rate, 2),
            "seconds": round(dur, 2),
        }
        print(f"[{idx + 1}/{len(rows)}] {wave}: {dur:.2f}s (raw {len(raw_audio)/a.rate:.2f}s) in {time.perf_counter()-t0:.1f}s  {tag}")

    update_manifest(a.out, manifest_updates)
    with open(meta_path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(
            {
                "provider": "elevenlabs",
                "model": a.model,
                "rate": a.rate,
                "voices": voice_ids,
                "lines": dict(sorted(meta_entries.items())),
            },
            f,
            indent=2,
        )
    print(f"Done: {len(manifest_updates)} lines in {time.perf_counter() - started:.1f}s -> {a.out}")


if __name__ == "__main__":
    main()
