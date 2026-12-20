"""blam-players.py: the running game's Blam players, read from outside the game.

The simulation keeps its players array per thread (TLS slot of
HaloSimulation_tag_release.dll, +0x30; 0x4b0 bytes a player, 0x500 on CU5; the
game globals at +0x60). This walks every thread of HaloCampaignEvolved, finds
the one with a running game, and prints each player: salt, flags (+4: bit 0
active, bit 3 waiting for its first spawn, 0x8000 joined in progress), machine
(+0x1a) and unit (+0x28, -1 = no biped) and team (the options entry's team).
tools/remote/jip-test.mjs reads it to tell a joiner that spawned from one that
did not. Read-only.

Each player also gets its local user (TLS+0x118, +0x34 + 4p: 0-3 for a player
this machine controls, -1 for another machine's) and, when its unit is a live
object, the unit's position, velocity and parent from the object table
(TLS+0x20; docs/re/lift_push.md). Positions are world units: Unreal's are
these x 304.8 with y negated.

    python tools/remote/blam-players.py [--json] [--pid N]

--pid picks one copy when several run (tools/remote/instances.mjs).
"""
import ctypes
import ctypes.wintypes as w
import json
import struct
import subprocess
import sys

import pefile

k = ctypes.WinDLL("kernel32")
psapi = ctypes.WinDLL("psapi")
nt = ctypes.WinDLL("ntdll")


class THREADENTRY32(ctypes.Structure):
    _fields_ = [("dwSize", w.DWORD), ("cntUsage", w.DWORD), ("th32ThreadID", w.DWORD),
                ("th32OwnerProcessID", w.DWORD), ("tpBasePri", ctypes.c_long),
                ("tpDeltaPri", ctypes.c_long), ("dwFlags", w.DWORD)]


def main():
    if "--pid" in sys.argv:
        out = sys.argv[sys.argv.index("--pid") + 1]
    else:
        out = subprocess.run(["powershell", "-NoProfile", "-Command", "(Get-Process HaloCampaignEvolved).Id"],
                             capture_output=True, text=True).stdout.strip()
    if not out:
        print(json.dumps({"error": "the game is not running"}) if "--json" in sys.argv else "the game is not running")
        return 1
    pid = int(out.splitlines()[0])
    h = k.OpenProcess(0x0410, False, pid)
    mods = (ctypes.c_void_p * 2048)()
    need = w.DWORD()
    psapi.EnumProcessModulesEx(h, mods, ctypes.sizeof(mods), ctypes.byref(need), 3)
    sim = None
    sim_path = None
    for m in mods[:need.value // 8]:
        name = ctypes.create_unicode_buffer(260)
        psapi.GetModuleBaseNameW(h, ctypes.c_void_p(m), name, 260)
        if name.value.lower().startswith("halosimulation"):
            sim = m
            full = ctypes.create_unicode_buffer(1024)
            psapi.GetModuleFileNameExW(h, ctypes.c_void_p(m), full, 1024)
            sim_path = full.value

    def read(address, n):
        buf = ctypes.create_string_buffer(n)
        got = ctypes.c_size_t()
        if not address or not k.ReadProcessMemory(h, ctypes.c_void_p(address), buf, n, ctypes.byref(got)):
            return None
        return buf.raw

    def q(address):
        raw = read(address, 8)
        return struct.unpack("<Q", raw)[0] if raw else 0

    def unit_state(block, handle):
        """Position, velocity and parent of the object `handle` names, or None
        (checked: the table's magic and stride, the entry's salt)."""
        if handle in (0, 0xffffffff) or not handle >> 16:
            return None
        index, salt = handle & 0xffff, (handle >> 16) & 0xffff
        table = q(block + 0x20)
        head = read(table, 0x60) if table else None
        if (not head or struct.unpack_from("<I", head, 0x28)[0] != 0x64407440
                or struct.unpack_from("<I", head, 0x20)[0] != 0x18):
            return None
        count = struct.unpack_from("<I", head, 0x44)[0]
        data = struct.unpack_from("<Q", head, 0x50)[0]
        if index >= count:
            return None
        # The salt alone: +0x0c is the object's index on the host, which is
        # this table's own index only on the host (a client's 84 read 139).
        entry = read(data + index * 0x18, 0x18)
        if not entry or struct.unpack_from("<H", entry, 0)[0] != salt:
            return None
        datum = struct.unpack_from("<Q", entry, 0x10)[0]
        body = read(datum, 0x74) if datum else None
        if not body:
            return None
        return {
            "type": struct.unpack_from("<H", entry, 4)[0],
            "parent": struct.unpack_from("<i", body, 0x14)[0],
            "at": [round(v, 4) for v in struct.unpack_from("<3f", body, 0x44)],
            "velocity": [round(v, 4) for v in struct.unpack_from("<3f", body, 0x68)],
        }

    sim_pe = pefile.PE(sim_path, fast_load=True)
    tls_dir = sim_pe.OPTIONAL_HEADER.DATA_DIRECTORY[9]
    tls_index = struct.unpack("<I", read(q(sim + tls_dir.VirtualAddress + 0x10), 4))[0]
    # CU5 widened the player record (0x4b0 -> 0x500) and moved what follows it
    # in the record and in the options table (native/lobby's is_cu5_sim).
    cu5 = sim_pe.FILE_HEADER.TimeDateStamp in (0x6b0f0a65, 0x6b21bb78, 0x6b21bd9a)
    stride = 0x500 if cu5 else 0x4b0
    team_index_off = 0x4f4 if cu5 else 0x4a4
    # g is the game globals pointer. The game options begin at g + 0x10.
    options_off, machines_off = 0x2e0, 0x26c
    options_stride, options_team = (0xc8, 0xc0) if cu5 else (0xb0, 0xa8)

    result = {"players": []}
    snapshot = k.CreateToolhelp32Snapshot(4, 0)
    entry = THREADENTRY32()
    entry.dwSize = ctypes.sizeof(THREADENTRY32)
    more = k.Thread32First(snapshot, ctypes.byref(entry))
    while more and not result["players"]:
        if entry.th32OwnerProcessID == pid:
            thread = k.OpenThread(0x40, False, entry.th32ThreadID)
            info = (ctypes.c_byte * 48)()
            if thread and nt.NtQueryInformationThread(thread, 0, info, 48, None) == 0:
                teb = struct.unpack_from("<Q", bytes(info), 8)[0]
                tls = q(teb + 0x58)
                block = q(tls + tls_index * 8) if tls else 0
                g = q(block + 0x60) if block else 0
                head = read(g, 2) if g else None
                if head and head[1]:
                    users = q(block + 0x118)
                    players = q(block + 0x30)
                    data = q(players + 0x50)
                    capacity = struct.unpack("<i", read(players + 0x2c, 4))[0]
                    for i in range(min(capacity, 16)):
                        e = read(data + i * stride, 0x30)
                        tail = read(data + i * stride + 0xa8, 8) or bytes(8)
                        team_index = read(data + i * stride + team_index_off, 4)
                        salt = struct.unpack_from("<H", e, 0)[0]
                        if salt:
                            unit = struct.unpack_from("<i", e, 0x28)[0]
                            user = read(users + 0x34 + i * 4, 4) if users else None
                            # The game's options entry for this slot holds the team.
                            team = read(g + options_off + i * options_stride + options_team, 1)
                            result["players"].append({
                                "index": i, "salt": salt, "flags": struct.unpack_from("<I", e, 4)[0],
                                "machine": struct.unpack_from("<h", e, 0x1a)[0],
                                "unit": unit,
                                "local_user": struct.unpack("<i", user)[0] if user else None,
                                "unit_state": unit_state(block, unit & 0xffffffff),
                                "team": struct.unpack("<b", team)[0] if team else None,
                                # The player's own record: the team it asked for (+0xad)
                                # and the team it is on (+0x4a4).
                                "requested": struct.unpack_from("<b", tail, 5)[0],
                                "on": struct.unpack("<i", team_index)[0] if team_index else None,
                            })
                    result["machines"] = struct.unpack("<I", read(g + machines_off, 4))[0]
            if thread:
                k.CloseHandle(thread)
        more = k.Thread32Next(snapshot, ctypes.byref(entry))
    if "--json" in sys.argv:
        print(json.dumps(result))
    else:
        if not result["players"]:
            print("no running game")
        for p in result["players"]:
            u = p["unit_state"]
            where = (f" at ({u['at'][0]:.3f}, {u['at'][1]:.3f}, {u['at'][2]:.3f}) v ({u['velocity'][0]:.2f}, "
                     f"{u['velocity'][1]:.2f}, {u['velocity'][2]:.2f}) type {u['type']} parent {u['parent']}") if u else ""
            print(f"player {p['index']}: salt {p['salt']:04x} flags {p['flags']:08x} machine {p['machine']} unit {p['unit']} team {p['team']} requested {p['requested']} on {p['on']} user {p['local_user']}{where}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
