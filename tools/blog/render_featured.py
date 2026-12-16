"""Render a 1200x630 featured blog image from an HTML card template via headless Edge/Chrome.

Supports substituting `{{KEY}}` placeholders via `--var KEY=VAL`, encoding to
`.jpg` (q90), `.webp` (q90 via Pillow if installed), or `.png`, and verifies the
resulting file is non-empty and exactly 1200x630 pixels.

Usage:
    python tools/blog/render_featured.py --html tools/blog/template-game-update.html \
        --out hub/public/blog-images/firefight-update/featured.jpg \
        --var EYEBROW="GAME UPDATE BREAKDOWN" --var TITLE_MAIN="Firefight" ...
"""

from __future__ import annotations

import argparse
import html
import os
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

DEFAULTS = {
    "EYEBROW": "GAME UPDATE BREAKDOWN",
    "TITLE_MAIN": "Firefight Update",
    "TITLE_ACCENT": "Under the Hood",
    "SUBTITLE": "Every file, tag, UE asset, ScriptObject, localization string, and binary delta measured from the shipped containers.",
    "FOOTER": "MJOLNIRCORE.COM // MEASURED CONTAINER & BINARY DIFF",
    "CARD_HEADER": "DIFF TELEMETRY",
    "BADGE": "VERIFIED",
    "STAT1_VAL": "0",
    "STAT1_LBL": "Tags Changed",
    "STAT2_VAL": "0",
    "STAT2_LBL": "UE Assets",
    "STAT3_VAL": "0",
    "STAT3_LBL": "New Scripts",
    "STAT4_VAL": "0",
    "STAT4_LBL": "Strings",
    "FINDING1": "Tag definitions & payload deltas",
    "FINDING2": "Unreal maps, UI, & ScriptObjects",
    "FINDING3": "Engine binary & HaloScript opcode changes",
    "FINDING4": "MJOLNIR native & Lua compatibility",
}

BROWSER_CANDIDATES = [
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
]


def find_browser() -> str:
    for name in ("msedge", "chrome", "google-chrome", "chromium"):
        found = shutil.which(name)
        if found:
            return found
    for path in BROWSER_CANDIDATES:
        if os.path.isfile(path):
            return path
    raise FileNotFoundError("Could not find Edge or Chrome executable for headless rendering")


def read_image_dimensions(path: Path) -> tuple[int, int]:
    data = path.read_bytes()
    ext = path.suffix.lower()
    if ext == ".png" and data[:8] == b"\x89PNG\r\n\x1a\n":
        w, h = struct.unpack_from(">II", data, 16)
        return w, h
    if ext in (".jpg", ".jpeg") and data[:2] == b"\xff\xd8":
        i = 2
        while i + 9 < len(data):
            if data[i] != 0xFF:
                i += 1
                continue
            marker = data[i + 1]
            if marker in (0xC0, 0xC1, 0xC2, 0xC3):
                h, w = struct.unpack_from(">HH", data, i + 5)
                return w, h
            if marker in (0xD8, 0xD9) or (0xD0 <= marker <= 0xD7):
                i += 2
                continue
            seg_len = struct.unpack_from(">H", data, i + 2)[0]
            i += 2 + seg_len
        raise ValueError(f"Could not find JPEG SOF marker in {path}")
    if ext == ".webp" and data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        try:
            from PIL import Image

            with Image.open(path) as im:
                return im.size
        except ImportError:
            pass
    try:
        from PIL import Image

        with Image.open(path) as im:
            return im.size
    except Exception as exc:
        raise ValueError(f"Unsupported or unreadable image format {path}: {exc}") from exc


def convert_png(png_path: Path, out_path: Path) -> None:
    ext = out_path.suffix.lower()
    out_path.parent.mkdir(parents=True, exist_ok=True)
    if ext == ".png":
        shutil.copyfile(png_path, out_path)
        return
    try:
        from PIL import Image

        with Image.open(png_path) as im:
            rgb = im.convert("RGB")
            rgb.save(out_path, quality=90)
            return
    except ImportError:
        if ext == ".webp":
            raise RuntimeError("Pillow is required to encode .webp outputs")

    # Windows PowerShell System.Drawing fallback for .jpg without Pillow
    ps_script = f"""
Add-Type -AssemblyName System.Drawing
$bmp = [System.Drawing.Bitmap]::FromFile('{str(png_path).replace("'", "''")}')
$enc = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object {{ $_.MimeType -eq 'image/jpeg' }}
$ep = New-Object System.Drawing.Imaging.EncoderParameters(1)
$ep.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter([System.Drawing.Imaging.Encoder]::Quality, 90L)
$bmp.Save('{str(out_path).replace("'", "''")}', $enc, $ep)
$bmp.Dispose()
"""
    subprocess.run(["powershell", "-NoProfile", "-Command", ps_script], check=True)


def render_html(template_text: str, vars_map: dict[str, str], raw_vars: set[str]) -> str:
    merged = {**DEFAULTS, **vars_map}
    rendered = template_text
    for k, v in merged.items():
        val = v if k in raw_vars else html.escape(v)
        rendered = rendered.replace(f"{{{{{k}}}}}", val)
    return rendered


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--html", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--var", action="append", default=[], help="Placeholder KEY=VALUE override")
    ap.add_argument("--raw-var", action="append", default=[], help="Comma-separated placeholder keys allowed unescaped")
    ap.add_argument("--write-html", type=Path, help="Optional path to save substituted HTML (e.g. blog/featured/<slug>.html)")
    args = ap.parse_args()

    vars_map: dict[str, str] = {}
    for item in args.var:
        if "=" not in item:
            ap.error(f"--var expects KEY=VALUE, got {item!r}")
        k, v = item.split("=", 1)
        vars_map[k] = v
    raw_vars: set[str] = set()
    for grp in args.raw_var:
        raw_vars.update(s.strip() for s in grp.split(",") if s.strip())

    template_text = args.html.read_text(encoding="utf-8")
    final_html = render_html(template_text, vars_map, raw_vars)

    if args.write_html:
        args.write_html.parent.mkdir(parents=True, exist_ok=True)
        args.write_html.write_text(final_html, encoding="utf-8")

    browser = find_browser()
    with tempfile.TemporaryDirectory(prefix="mjolnir-card-") as tmpdir:
        tmp = Path(tmpdir)
        html_path = tmp / "card.html"
        png_path = tmp / "card.png"
        html_path.write_text(final_html, encoding="utf-8")
        cmd = [
            browser,
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--hide-scrollbars",
            "--force-device-scale-factor=1",
            "--window-size=1200,630",
            f"--screenshot={png_path}",
            html_path.resolve().as_uri(),
        ]
        subprocess.run(cmd, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        if not png_path.exists() or png_path.stat().st_size == 0:
            raise RuntimeError("Headless browser failed to produce screenshot")
        convert_png(png_path, args.out)

    w, h = read_image_dimensions(args.out)
    if (w, h) != (1200, 630):
        raise RuntimeError(f"Expected 1200x630 image, got {w}x{h} at {args.out}")
    print(f"wrote {args.out} ({w}x{h}, {args.out.stat().st_size:,} B)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
