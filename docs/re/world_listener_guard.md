# World listener guard (#262)

The most common joiner crash in launcher crash reports was a BlamEngine world
tracker calling a listener that had already been destroyed, a few seconds into
a new map. MJOLNIRLobby 0.38.7 hooks the tracker and takes such a listener out
of its set before the tracker's pass reaches it. This note records the
mechanism and how the guard was proven.

Build pin: Steam CU4, `HaloCampaignEvolved.exe` 2026.08.11.1121610.2
(`Rel-i343-Meteorite-2607-CU4`). Addresses are RVAs in that file.

## The crash

| Source | What it shows | Label |
|---|---|---|
| Hub crash reports since 2026-10-26 | 4 of 5 reports fault at `exe+0x7b8516a`, from 3 players, every one `role: client`, on IVT, BCK, COA and DRL. Three came from the 2026-11-28 playtest. All read address `0x8`. | data |
| PC 3, 2026-11-29 19:32 | A joiner on Pelican Warfare after about eight map loads. Same address, reading `0xffffffffffffffff`. | live |

The instruction at `exe+0x7b8516a` is the indirect call through slot 1 of a
listener's vtable. The listener came from the tracker's set, and its vtable
read was 0 (the hub's reports) or garbage (PC 3). It had been destroyed while
still in the set.

## The tracker

A world subsystem of the BlamEngine module (vtable `exe+0xc14a1c0`), one per
world. Each listener is an object inside a larger object, and the tracker keeps
pointers to them in a set at `+0x180`. Its allocation bits are at `+0x190`, its
hash at `+0x1b8`.

| RVA | Role | Label |
|---|---|---|
| `0x7b84850` | Add a listener to the set. | traced |
| `0x7b84c70` | Remove a listener. It returns 1 when the listener was there, and clears the byte at listener `+8`. | traced |
| `0x7b85070` | The update pass. For each listener it calls slot 1 (the listener's simulation object handle), looks that handle up in the module's object table, checks the classes, and calls slot 4 to update the listener from the object. | traced |
| `0x7b84f90` | A second pass over the same set that calls each listener's slot 5. It is bound by the same delegate binder (`0x7b844f0`). It never ran in the tests below, but a destroyed listener would crash it too. | traced |
| `0x7ba98f0` | The delegate thunk the pass is called through. It holds the tracker as a weak object pointer. | traced |
| `0x7b2fcb0` | A world's tracker: the world's subsystem collection (`UWorld+0x848`) asked for the tracker's class. | traced |

Listeners remove themselves by asking their world for its tracker. That covers
the listen call (`0x7b20690`, which moves a listener from its old world's
tracker to the new one's), the audio world listener's destructor (`0x7b1e8c0`)
and the other removers (`0x7b35690`, `0x7b35700`, `0x7b89b90`, `0x7b8f6e0`).
Each skips the removal when the lookup returns nothing. `0x7b89b90` also skips
it when the tracker is flagged for destruction (object flag `0x40000000`). A
listener destroyed when its world no longer answers therefore stays in a set
that may still be walked. **inferred**: no natural leak was caught (below), so
which remover leaks is not known.

Measured with the guard's counters on two PCs (**live**):

- **Per match:** about 6 to 11 adds and 2 to 7 removes on both machines. The
  update pass runs only on the joiner, once per match, a few seconds after the
  map loads. That matches the crash: joiners only, a few seconds into a map.
- **The four listeners** still registered at a map change, on BGL and PWR,
  host and joiner alike:
  - the tracker's own `+0x30`, vtable `exe+0xc148440`;
  - the audio world listener, vtable `exe+0xc14d2b0`, added by the sync
    module's world listener through `0x7b20690`;
  - two more, vtables `exe+0xc163820` and `exe+0xc128740`, added through
    `0x7b898d0` and `0x7b8f4c0`.
- **They don't pile up:** the next world's removes take most of them out.
- **A joiner who came in mid-match** showed no tracker activity in that world:
  no adds, removes or passes. Our join path builds its game without the sync
  module's listeners, the gap the audio bind fills (`0x7b20690` there finds no
  tracker).

## The guard

`native/lobby/listener_guard.h` holds the hooks; the portable logic is in
`listener_guard_core.h` and is tested by `test_listener_guard.c`
(`test-listener-guard.ps1`, run in CI).

- **Add:** record the tracker, the listener, the listener's vtable at that
  moment, and the three return addresses that added it.
- **Remove:** forget the record when the tracker confirms the removal.
- **Before either pass:**
  - Find this tracker's records whose listener's vtable has changed or can no
    longer be read. A destructor ends on a base class's vtable, so a destroyed
    listener shows before its memory is reused.
  - Take each one out of the set with the game's own remove, putting back the
    byte at `+8` that the remove clears, which now belongs to whatever reuses
    the memory. Then log it with the code that added it.
  - A record the remove does not find in the set belongs to a dead tracker,
    with a new one now at the same address. It is dropped quietly, with no
    write-back and no count.
  - Then compare the set's own count of listeners (`+0x188` less `+0x1b4`)
    with the guard's, and log any gap: listeners the guard never saw added,
    which it could not protect.
- **At each travel:** log the counts and the listeners still registered, with
  their adders. A playtest's `fireteam.log` shows `listeners: N adds, N
  removes, N update and N slot-5 passes; last pass's set held N, guard knew N;
  ...` and, for any listener taken out, its adder as exe offsets.

The four functions are found by 24-byte patterns. A build where they differ
keeps its own code, and the log says so. `mjolnir_listener_guard_selftest`
ships in the DLL. It only arms the self-test below, and does nothing until a
pass.

## How it was proven (2026-11-29, PC 1 host, PC 3 joiner)

- **Self-test** (`mjolnir_listener_guard_selftest`, armed from Lua). At the
  next pass, a fake listener is added through the game's add and then marked
  destroyed with a null vtable, as the hub's reports read. On PC 3 the guard
  took it out, the game's pass ran, and the game's remove confirmed the fake
  was gone. **live**
- **Negative control.** A throwaway build added the fake without recording
  it. PC 3 crashed one second later at `exe+0x7b8516a` reading `0x8`, the hub
  reports' exact signature. **live**
- **Soak.** **live**
  - 31 map loads as a joiner on an earlier build, across BGL, SNC and BWS CTF
    quick matches and their post-game frontends: no crash.
  - On the final build: a BGL match with the self-test, a join in progress on
    DST (the audio bind logged its repair, and nothing was taken out), and a
    Pelican Warfare match.
  - At every pass the set's count equalled the guard's, so every add went
    through the hooks.
  - No natural leak was taken out.

## Open questions

- **Which listener leaks?** Answered 2026-12-19 (below). The original note:
  not caught on BGL CTF with two players. The
  crashes came from Pelican Warfare and the playtest maps, with more players
  and with joins in progress. The guard's log names the adder the first time
  it takes one out; read it from the next playtest's logs.
- **The other two #262 signatures** (`exe+0x7a1adcb` and `exe+0x355f092`,
  October) are delegate handlers on `UWorld+0x3e0` and a BlamEngine teardown.
  They are not this pass, and the guard does not cover them. No hub report
  shows either since #266.
- **Game Pass build:** untested. The patterns may not match its exe; the log
  says so if they don't.

## The leak found: our own audio bind (2026-12-19)

A hub crash report from Steam CU5 (a joiner, twelve seconds into the second
map of a session) had the update pass's signature at its CU5 address, exe
`+0x7e1187a`, with the guard hooked and its pass run. The player sent the
full dump, and it holds the guard's records (**data**):

- The tracker's set held five listeners and the guard knew all five.
- The fifth record's listener held `0x23c00000018` when it was added, and
  still did at the crash. It was added already destroyed, so its vtable
  never changed and the guard took it for alive.
- Its adder was the tracker listen call (CU5 `0x7d9fc80`) with no exe frame
  above it: the lobby DLL's joiner audio bind, called from Lua. The DLL's
  variables held that listener's block as the one it had just bound.

So the listener that leaks is one the audio bind adds itself, from a block
of the previous match that has been freed
([client_sound_roles.md](client_sound_roles.md) has the mechanism and the
fix). The bind shipped on 2026-10-24 and the hub's first report of this
crash is from 2026-10-26, so the CU4 reports are most likely the same thing
(**inferred**: no CU4 dump was read again).

The guard changed with it (MJOLNIRLobby 0.46.1):

- **Add:** every listener's vtable is in the exe. A listener added with
  anything else there (or unreadable) is recorded as dead, logged with its
  adder, and taken out before the next pass like any other stale one.
- The self-test's fake listener is now added with a vtable of the game's
  (the tracker's own), so it still tests a listener destroyed after its add.

## History

- 2026-11-29: mechanism traced from PC 3's dump and the hub's reports; guard
  added in MJOLNIRLobby 0.38.7 (#262).
- 2026-12-19: a CU5 report's full dump named the leak, the joiner audio bind
  on a freed block. Fixed there, and the guard now catches a listener added
  already destroyed (MJOLNIRLobby 0.46.1).
