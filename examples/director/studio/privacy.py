"""Fail closed on common local identifiers in a Signal export. Also review all art and audio."""

import os
import re
import unicodedata
from pathlib import Path

# Look for text runs instead of matching two random bytes in meshes and audio.
RUNS = [
    (re.compile(rb"[\x20-\x7e]{5,}"), "ascii"),
    (re.compile(rb"(?:[\x20-\x7e]\x00){5,}"), "utf-16-le"),
    (re.compile(rb"(?:\x00[\x20-\x7e]){5,}"), "utf-16-be"),
]
FIELDS = {
    "home or drive path": re.compile(
        r"(?i)(?:\b[a-z]:[\\/]+[\w .-]{4,}[\\/]|[\\/](?:users|home|appdata|documents and settings)[\\/]|file:///|\\\\[\w.-]+\\[\w.-]+\\)"
    ),
    "editor or account metadata": re.compile(
        r"(?i)(?:MovieSceneMetaData_(?:Author|Notes|Created)|SecurityToken\s*=|EpicAccountId=|LoginId=|76561\d{12}\b|S-1-5-21-\d{6,})"
    ),
    "email address": re.compile(r"(?i)[a-z0-9.+_-]+@[a-z0-9.-]+\.[a-z]{2,}"),
}
IMPORT = re.compile(r'"RelativeFilename"\s*:\s*"([^"]*)"')
IMPORTS = {
    "A_Relay.uasset": "Relay.fbx",
    "A_RelayB.uasset": "A_RelayB.fbx",
    "Relay.uasset": "Relay.fbx",
    "S_Arrival.uasset": "S_Arrival.wav",
    "S_Departure.uasset": "S_Departure.wav",
}


def audit(name, data):
    def reject(what):
        # No matched values in public logs or test results.
        raise ValueError(f"{name} contains {what}. Check the source before sharing.")

    # Optional markers let an author check for their name or studio directory
    # even when they differ from this machine's account and hostname.
    markers = [
        os.getenv("USERNAME"),
        os.getenv("COMPUTERNAME"),
        *os.getenv("SIGNAL_PRIVATE_TERMS", "").split("|"),
    ]
    folded = data.lower()
    for term in markers:
        if not term or len(term.strip()) < 3:
            continue
        for form in ("NFC", "NFD"):
            value = unicodedata.normalize(form, term.strip())
            for encoding in ("utf-8", "utf-16-le", "utf-16-be"):
                raw = value.encode(encoding).lower()
                if raw in folded and (
                    not value.isascii()
                    or re.search(
                        rb"(?<![a-z0-9])" + re.escape(raw) + rb"(?![a-z0-9])", folded
                    )
                ):
                    reject("a local identifier")
    found = []
    for pattern, encoding in RUNS:
        for match in pattern.finditer(data):
            text = match[0].decode(encoding)
            for label, rule in FIELDS.items():
                if rule.search(text):
                    reject(label)
            found.extend(IMPORT.findall(text))
    expected = IMPORTS.get(Path(name).name)
    if expected:
        if not found or set(found) != {"../../../../SourceArt/" + expected}:
            reject("an unexpected source art reference")
    elif found:
        reject("an unexpected import")
