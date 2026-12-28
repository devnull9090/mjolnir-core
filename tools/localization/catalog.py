#!/usr/bin/env python3
"""Export English defaults, create a language pack or check all shipped translations.

Only Python's standard library is needed. This reads source text and JSON. It
does not execute mods, load a native library or require an installed game.
"""

import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
MODS = ROOT / "mods"
CORE = MODS / "MJOLNIRCore"
LOCALES = CORE / "Locales"
MANIFEST = CORE / "mod.json"
# Keep the supported Lua patterns intentionally small. Fail on unextractable
# calls rather than silently skipping an English message.
CALL = re.compile(r"(?<![\w.])L(\.plural)?\s*\(")
STRING = re.compile(r'\s*("(?:[^"\\]|\\.)*")\s*([,)])')
TOKEN = re.compile(r"\{[a-zA-Z0-9_]+\}")
TAG = re.compile(r"[a-z]{2,3}(?:-[A-Za-z0-9]{2,8})*")


def no_duplicates(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def read(path):
    try:
        obj = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=no_duplicates)
    except ValueError as error:
        raise ValueError(f"{path}: {error}") from error
    if not isinstance(obj, dict):
        raise ValueError(f"{path}: expected a JSON object")
    return obj


def write(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def lua_messages(source, filename):
    """Extract literal L(key, text, ...) and L.plural(key, count, one, other, ...)."""
    for call in CALL.finditer(source):
        start = source.rfind("\n", 0, call.start()) + 1
        if source[start:call.start()].lstrip().startswith("--"):
            continue
        pos = call.end()
        # The adapter itself also defines L.plural and implements the dynamic
        # medal/mode helpers. Only its L("common.…", …) messages are literals.
        if filename.name == "Locale.lua" and not source.startswith('"common.', pos):
            continue

        def error(message):
            line = source.count("\n", 0, call.start()) + 1
            return ValueError(f"{filename}:{line}: {message}")

        def literal(more=False):
            nonlocal pos
            match = STRING.match(source, pos)
            if not match or (more and match[2] != ","):
                raise error("use a double-quoted literal for the key and each English message")
            pos = match.end()
            return json.loads(match[1])

        key = literal(more=True)
        if not re.fullmatch(r"[a-z]+\.[a-z0-9_.]+", key):
            raise error(f"invalid message key {key!r}")
        if call[1]:
            # The count may itself be a function call with comma-separated arguments.
            depth = 0
            for delimiter in re.finditer(r'"(?:[^"\\]|\\.)*"|[()[\]{},]', source[pos:]):
                token = delimiter[0]
                if token == "," and depth == 0:
                    pos += delimiter.end()
                    break
                if token in "([{":
                    depth += 1
                elif token in ")]}":
                    depth -= 1
                    if depth < 0:
                        raise error("missing count in L.plural")
            yield key, {"one": literal(more=True), "other": literal()}
        else:
            yield key, literal()


def dynamic_messages():
    """Canonical IDs and titles that come from game data instead of L literals."""
    hud = MODS / "MJOLNIRHud/Scripts"
    modes = (hud / "scoreboard.lua").read_text(encoding="utf-8")
    for key, title in re.findall(r'^\s+(\w+) = (?:\{ title = |(?:timed|flags)\()"([^"]+)"', modes, re.M):
        yield "mode." + key, title
    descriptors = (MODS / "MJOLNIRLevelLoader/Scripts/mode_descriptors.lua").read_text(encoding="utf-8")
    for key, title in re.findall(r'id = "(\w+)"[^\n]*\n\s*name = "([^"]+)"', descriptors):
        yield "mode." + key, title
    lobby = (MODS / "MJOLNIRLobby/Scripts/modes.lua").read_text(encoding="utf-8")
    short = lobby.split("local TILE_SHORT_NAMES = {", 1)[1].split("}", 1)[0]
    for key, title in re.findall(r'(\w+)\s*=\s*"([^"]+)"', short):
        yield f"mode.{key}.short", title

    native = (ROOT / "native/lobby/medals_core.h").read_text(encoding="utf-8")
    for key, title in re.findall(r'^\s*\{"(\w+)",\s*"([^"]+)",\s*"[^"]+",\s*"[^"]+",\s*MEDAL_', native, re.M):
        yield "medal." + key, title
    extra = (hud / "medals.lua").read_text(encoding="utf-8")
    titles = re.findall(r'"([^"]+)"', extra.split("local titles = {", 1)[1].split("}", 1)[0])
    counts = re.findall(r"\d+", extra.split("for rank, n in ipairs({", 1)[1].split("}", 1)[0])
    if len(titles) != len(counts):
        raise ValueError("survival medal ranks and names disagree")
    for count, title in zip(counts, titles):
        yield f"medal.survival_{count}_in_a_row", title
    for key, title in re.findall(r'(\w+_5x) = "([^"]+)"', extra):
        yield "medal." + key, title
    yield "medal.hero", extra.split('extra.hero = { title = "', 1)[1].split('"', 1)[0]


def english():
    result = {}

    def add(entries):
        for key, value in entries:
            section = result.setdefault(key.split(".")[0], {})
            if key in section and section[key] != value:
                raise ValueError(f"different English messages for {key}")
            section[key] = value

    for path in sorted(MODS.glob("*/Scripts/*.lua")):
        add(lua_messages(path.read_text(encoding="utf-8"), path))
    add(dynamic_messages())
    loader = (CORE / "Scripts/Language.lua").read_text(encoding="utf-8")
    sections = set(re.findall(r'"(\w+)"', loader.split("local sections = {", 1)[1].split("}", 1)[0]))
    if result.keys() != sections:
        raise ValueError(f"update Language.lua sections: {sorted(result.keys() ^ sections)}")
    return {section: dict(sorted(data.items())) for section, data in sorted(result.items())}


def validate(key, expected, value):
    if isinstance(expected, dict):
        if not isinstance(value, dict) or value.keys() != expected.keys():
            raise ValueError(f"{key}: expected both 'one' and 'other' plural forms")
        for form, text in expected.items():
            validate(f"{key}.{form}", text, value[form])
        return
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{key}: expected a non-empty string")
    if any(ord(c) < 32 and c not in "\n\t" for c in value):
        raise ValueError(f"{key}: unexpected control character")
    if key == "common.keyboard_extra" and len(value) != 10:
        raise ValueError(f"{key}: the controller row must contain exactly 10 characters")
    tokens = sorted(TOKEN.findall(expected))
    if sorted(TOKEN.findall(value)) != tokens or re.search(r"[{}]", TOKEN.sub("", value)):
        raise ValueError(f"{key}: expected placeholders {tokens}")


def check_pack(folder, reference):
    files = {f.stem for f in folder.glob("*.json")}
    if reference.keys() != files:
        raise ValueError(f"{folder}: missing or unknown sections {sorted(reference.keys() ^ files)}")
    for section, defaults in reference.items():
        path = folder / f"{section}.json"
        messages = read(path)
        for label, diff in (("missing", defaults.keys() - messages.keys()), ("unknown", messages.keys() - defaults.keys())):
            if diff:
                raise ValueError(f"{path}: {label} keys: {', '.join(sorted(diff))}")
        for key, value in messages.items():
            try:
                validate(key, defaults[key], value)
            except ValueError as error:
                raise ValueError(f"{path}: {error}") from error


def export(folder, reference):
    folder.mkdir(parents=True, exist_ok=False)
    for section, defaults in reference.items():
        write(folder / f"{section}.json", defaults)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check", help="validate all registered packs")
    dump = commands.add_parser("export", help="write an English reference to a new directory")
    dump.add_argument("directory", type=Path)
    init = commands.add_parser("init", help="create and register a new language using English defaults")
    init.add_argument("tag", help="language tag such as fr or pt-BR")
    init.add_argument("name", help="display name in that language")
    args = parser.parse_args()
    reference = english()
    count = sum(len(values) for values in reference.values())
    if args.command == "export":
        export(args.directory, reference)
        print(f"Wrote {count} English messages to {args.directory}")
        return

    manifest = read(MANIFEST)
    field = next(f for f in manifest["settings"] if f["key"] == "language")
    options = field["options"]
    tags = [o["value"] for o in options]
    if tags[:2] != ["auto", "en"] or field["default"] != "auto":
        raise ValueError("Core must support Follow game language and the English fallback")
    if len({t.lower() for t in tags}) != len(tags) or not all(TAG.fullmatch(t) for t in tags[1:]):
        raise ValueError("invalid or duplicate language option in Core mod.json")
    if args.command == "init":
        if not TAG.fullmatch(args.tag) or args.tag.lower() in {t.lower() for t in tags}:
            raise ValueError("choose a new language tag such as fr or pt-BR")
        if not args.name.strip() or not args.name.isprintable():
            raise ValueError("provide a non-empty display name")
        folder = LOCALES / args.tag
        export(folder, reference)
        options.append({"value": args.tag, "label": args.name.strip()})
        write(MANIFEST, manifest)
        print(f"Translate {count} English messages in {folder} and run check.")
        return

    folders = {d.name for d in LOCALES.iterdir() if d.is_dir()}
    if folders != set(tags[2:]):
        raise ValueError(f"fix language options or folders: {sorted(folders ^ set(tags[2:]))}")
    for tag in tags[2:]:
        check_pack(LOCALES / tag, reference)
    print(f"OK: {count} messages in {len(reference)} sections, languages {', '.join(tags[1:])}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)
