"""Semantic schema diff between two `tag-definitions.json` corpora.

Detects:
- Added / removed tag groups
- Group `version` changes and `tag_count` deltas
- Struct changes (matched by `guid` first, then `name`): size shifts, added/removed fields,
  type/offset/size/options changes.

Usage:
    python tools/diff/defs_diff.py old_defs.json new_defs.json [--json out.json] [--md out.md]
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path


def _struct_key_map(structs: list[dict]) -> dict[str, dict]:
    by_key: dict[str, dict] = {}
    for s in structs:
        guid = s.get("guid") or ""
        key = f"guid:{guid}" if guid and set(guid) != {"0"} else f"name:{s.get('name', '')}"
        if key in by_key:
            key = f"{key}#{len(by_key)}"
        by_key[key] = s
    return by_key


def _diff_fields(old_fields: list[dict], new_fields: list[dict]) -> dict:
    # Pair by (offset, name) when unambiguous, else name occurrence order.
    def keyed(fields: list[dict]) -> dict[str, dict]:
        seen: dict[str, int] = {}
        out: dict[str, dict] = {}
        for f in fields:
            name = f.get("name", "")
            n = seen.get(name, 0) + 1
            seen[name] = n
            k = name if n == 1 else f"{name}#{n}"
            out[k] = f
        return out

    oa = keyed(old_fields)
    nb = keyed(new_fields)
    added = [
        {"field": k, "type_name": nb[k].get("type_name"), "offset": nb[k].get("offset"), "size": nb[k].get("size")}
        for k in sorted(set(nb) - set(oa))
    ]
    removed = [
        {"field": k, "type_name": oa[k].get("type_name"), "offset": oa[k].get("offset"), "size": oa[k].get("size")}
        for k in sorted(set(oa) - set(nb))
    ]
    changed = []
    for k in oa:
        if k not in nb:
            continue
        fa, fb = oa[k], nb[k]
        diffs = {}
        for prop in ("type_name", "offset", "size", "array_count"):
            if fa.get(prop) != fb.get(prop):
                diffs[prop] = {"before": fa.get(prop), "after": fb.get(prop)}
        if fa.get("options") != fb.get("options"):
            opts_a = fa.get("options") or []
            opts_b = fb.get("options") or []
            diffs["options"] = {
                "added": [x for x in opts_b if x not in opts_a],
                "removed": [x for x in opts_a if x not in opts_b],
            }
        if diffs:
            changed.append({"field": k, "changes": diffs})
    return {"added": added, "removed": removed, "changed": changed}


def diff_defs(old: dict, new: dict) -> dict:
    og = old.get("groups", {})
    ng = new.get("groups", {})

    added_groups = sorted(set(ng) - set(og))
    removed_groups = sorted(set(og) - set(ng))
    version_changes = []
    tag_count_deltas = []
    schema_changes = []

    for gname in sorted(set(og) & set(ng)):
        ga, gb = og[gname], ng[gname]
        if ga.get("version") != gb.get("version"):
            version_changes.append({"group": gname, "before": ga.get("version"), "after": gb.get("version")})
        ca, cb = ga.get("tag_count", 0), gb.get("tag_count", 0)
        if ca != cb:
            tag_count_deltas.append({"group": gname, "before": ca, "after": cb, "delta": cb - ca})

        sa = _struct_key_map(ga.get("structs", []))
        sb = _struct_key_map(gb.get("structs", []))
        s_added = [{"name": sb[k].get("name"), "guid": sb[k].get("guid"), "size": sb[k].get("size")} for k in sorted(set(sb) - set(sa))]
        s_removed = [{"name": sa[k].get("name"), "guid": sa[k].get("guid"), "size": sa[k].get("size")} for k in sorted(set(sa) - set(sb))]
        s_changed = []
        for k in sorted(set(sa) & set(sb)):
            st_a, st_b = sa[k], sb[k]
            size_changed = st_a.get("size") != st_b.get("size")
            fd = _diff_fields(st_a.get("fields", []), st_b.get("fields", []))
            if size_changed or fd["added"] or fd["removed"] or fd["changed"]:
                s_changed.append(
                    {
                        "name": st_b.get("name"),
                        "guid": st_b.get("guid"),
                        "size_before": st_a.get("size"),
                        "size_after": st_b.get("size"),
                        "fields": fd,
                    }
                )
        if s_added or s_removed or s_changed:
            schema_changes.append(
                {
                    "group": gname,
                    "structs_added": s_added,
                    "structs_removed": s_removed,
                    "structs_changed": s_changed,
                }
            )

    return {
        "old_build": old.get("build"),
        "new_build": new.get("build"),
        "group_count_before": len(og),
        "group_count_after": len(ng),
        "added_groups": added_groups,
        "removed_groups": removed_groups,
        "version_changes": version_changes,
        "tag_count_deltas": tag_count_deltas,
        "schema_changes": schema_changes,
    }


def render_markdown(rep: dict) -> str:
    lines = [
        "# Tag Definition Schema Diff",
        "",
        f"- **Old:** `{rep['old_build']}` ({rep['group_count_before']} groups)",
        f"- **New:** `{rep['new_build']}` ({rep['group_count_after']} groups)",
        f"- **Added groups:** {len(rep['added_groups'])}, **Removed:** {len(rep['removed_groups'])}, **Version bumps:** {len(rep['version_changes'])}, **Groups with struct/field edits:** {len(rep['schema_changes'])}",
        "",
    ]
    if rep["added_groups"]:
        lines.append(f"## Added Groups: {', '.join(rep['added_groups'])}")
    if rep["removed_groups"]:
        lines.append(f"## Removed Groups: {', '.join(rep['removed_groups'])}")
    if rep["version_changes"]:
        lines.append("## Group Version Changes")
        for v in rep["version_changes"]:
            lines.append(f"- `{v['group']}`: {v['before']} -> {v['after']}")
    if rep["schema_changes"]:
        lines.append("## Struct & Field Schema Changes")
        for g in rep["schema_changes"]:
            lines.append(f"- **`{g['group']}`**: +{len(g['structs_added'])} structs, -{len(g['structs_removed'])} structs, {len(g['structs_changed'])} edited")
            for st in g["structs_changed"][:15]:
                fd = st["fields"]
                lines.append(
                    f"  - `{st['name']}` (size {st['size_before']} -> {st['size_after']}): +{len(fd['added'])} fields, -{len(fd['removed'])} fields, {len(fd['changed'])} modified"
                )
    if rep["tag_count_deltas"]:
        lines.append("## Tag Count Deltas")
        for d in sorted(rep["tag_count_deltas"], key=lambda x: abs(x["delta"]), reverse=True)[:30]:
            lines.append(f"- `{d['group']}`: {d['before']} -> {d['after']} ({d['delta']:+d})")
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("old_defs", type=Path)
    ap.add_argument("new_defs", type=Path)
    ap.add_argument("--json", type=Path)
    ap.add_argument("--md", type=Path)
    args = ap.parse_args()

    old = json.loads(args.old_defs.read_text(encoding="utf-8"))
    new = json.loads(args.new_defs.read_text(encoding="utf-8"))
    rep = diff_defs(old, new)
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(rep, indent=2) + "\n", encoding="utf-8")
    md = render_markdown(rep)
    if args.md:
        args.md.parent.mkdir(parents=True, exist_ok=True)
        args.md.write_text(md, encoding="utf-8")
    print(md)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
