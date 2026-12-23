# Developer logs

Players can send their game's MJOLNIR logs to the developers in one click. The
launcher zips them, masks Windows user names, and uploads them to the hub under
the player's account. The hub stores the zip, emails the admins, and lists it
on `/moderation#logs`. Built for #499 after the 2026-11-28 playtest, where the
evidence for every disconnect was in logs on other players' PCs, above all the
host's.

## In the launcher

**Send developer logs** is in the account menu (the avatar, top right), so the
player is signed in. The dialog:

1. **Shows what will go** before anything is read. It lists every file with
   its size, or "last N of M" for a long log that is cut.
2. **Says plainly what the logs contain:**
   - what the mods wrote: joins, disconnects, matches, map loads, hitches;
   - the player's Steam or Xbox ID and lobby IDs, and the names of the
     players they played with, as the logs record them;
   - that the Windows user name is taken out of file paths.

   It also says who can read them (hub admins only) and for how long (90
   days).
3. **Takes an optional note:** "What happened, and roughly when?"
4. **Zips, then uploads,** with a progress bar for each. Cancel and Escape are
   locked while it sends.
5. **Ends with a reference** (the first 8 characters of the report id), for a
   player who was asked for their logs.

The work is in `apps/launcher/src-tauri/src/devlogs.rs` (commands
`dev_logs_preview` and `dev_logs_send`, progress on the `dev-logs` event). The
dialog is `apps/launcher/src/components/DevLogsDialog.tsx`.

## What goes

An allow-list, never "everything in the folder":

| From | Files |
| --- | --- |
| The game's `ue4ss` folder, 5 folders deep | every `*.log`: `UE4SS.log`, `MJOLNIRLobby/native/fireteam.log`, `MJOLNIRLevelLoader/native/map_registry.log`, `MJOLNIRHud/hitches*.log`, `bench.log`, ... |
| The same folder, by name | `Mods/MJOLNIRLevelLoader/breadcrumbs.txt`, `Mods/MJOLNIRHud/last_match.txt`, `Mods/mods.txt` |
| The launcher's `crash-reports\<id>\` | the `UE4SS.log` kept beside each past crash (the game overwrites `UE4SS.log` at every launch, so these are the only copies of older sessions) |
| `%LOCALAPPDATA%\Meteorite\Saved\Logs` | `Meteorite.log` (near empty in Shipping) |

**What never goes:**
- anything else in `ue4ss`, including the Lobby's request, reply, connection
  and session `.txt` files, which hold join strings;
- the launcher's own config, which holds the hub key.

A scan of a dev PC's logs on 2026-11-29 found no hub keys, bearer tokens or
join strings in any of them; only Windows user paths, which are masked.

**Size limits:**
- **Per file:** the last 48 MiB, cut at a line start. `fireteam.log` only
  grows: 17 MB after a few weeks on the dev PC, about 0.4 MB an evening before
  the `net:` lines (about 0.3 MB more an hour of multiplayer since
  MJOLNIRLobby 0.38.9), so 48 MiB still reaches back well past a playtest a
  player is asked about days later.
- **In all:** 256 MiB, the smallest files first, so a huge log is cut rather
  than a small one dropped.
- **Typical send:** the dev PC's 32 files, 37 MB, zip to 2.6 MB in under
  2 seconds.

**`report.json` in the zip** carries:
- the launcher version and the installed hub and code mods;
- every file's size, the bytes sent, whether it was cut, and when it was last
  written (UTC);
- the player's clock: `sent_local` (with the zone name) and
  `utc_offset_minutes`.

The clock matters because the mods' logs are local time with no date or zone.
To line a host's `fireteam.log` up with a joiner's, convert both with their
offsets.

## Reading a drop in `fireteam.log`

Since MJOLNIRLobby 0.38.9 (#498), `fireteam.log` follows every other device
in the game's PlayFab Party network, which carries all of a match's traffic.
The lines start with `net:`, and their logic is `native/lobby/net_stats_core.h`.

| Line | When | What it says |
| --- | --- | --- |
| `net: peer 2: relay connection, endpoints 42,43,44, entity 4537…` | once per device | its number for this network; relay or direct; its Party endpoints (the Blam transport uses one per channel); the PlayFab entity, the same id the `lobby:` member lines use |
| `net: relay 23 ms; packets out 1061 (retried 6, 0.6%), in 1023, dropped 6; sends queued 0, timed out 0 (last 10 s)` | every 10 s | the whole network over the window: Party's relay round trip and protocol packets. Retries and drops are for all peers together |
| `net: peer 2 avg rtt 210 ms; in 1007 msgs, last 0.00 s ago; out queued 0 active 0, timed out 0, canceled 0` | every 10 s | per device: messages it sent us in the window, how long ago the last one came, and our sends to it that are waiting, in flight, timed out or canceled |
| `net: peer 2 quiet 3.2 s; out queued 0 active 0, timed out 0` | each second, every 5 s after 10 s | a device that had been talking has sent nothing on any endpoint for 3 s or more; up to 60 s, then one last line |
| `net: peer 2: now a relay connection` | on a change | Party moved the device to its relay (or to a direct connection) |
| `net: peer 2 heard again after 5.2 s quiet` | once | the end of a silence of 3 s or more, even one that fell between two checks |
| `party: RemoteDeviceLeftNetwork (17) reason 1 (disconnected) …; net: peer 2, last heard 7.88 s before` | once | Party gives up on a device, with its reason |
| `close: channel … state 5 reason 9 (unreachable) from …` | each close, at most 12 in 30 s | the simulation closed its channel to a peer, with the reason's name where it is known. Each close also writes the 10 s lines at once, marked `at a channel close`. A close with `reason 10 (the peer closed it)` adds `the peer's reason N`, read from the peer's connect-closed (from MJOLNIRLobby 0.39.1) |
| `view: view … (type 4, channel … state 5) killed in mode 5, reason 1 (its channel closed), at sim+4dc2bc; from …` | each kill, at most 16 in 30 s | the simulation gave up on another machine and says why; the channel is the one the `close:` lines name. The machine that decides is usually the host, so the host's log has the reason. Also writes the 10 s lines at once (from MJOLNIRLobby 0.39.1) |
| `view: view … mode 5 -> 4 (id 1), at sim+4fccaa; from …` | each mode change, at most 48 in 30 s | a view changed state: a client's view of the host climbs 1 to 5 as it joins; 5 to 4 is a drop back to joining; `5 -> 0 without a reason` is an ordinary teardown when someone leaves |
| `sim: send connect-closed (size 12) ids … reason 9 (unreachable), from …` | each send, at most 24 in 30 s | the closing side tells the peer why |
| `host endpoint: the game had 3, the lobby says 48: corrected as endpoint 3 went (this would have ended the match here)` | when another player leaves | a joiner's game had taken that player's endpoint for the host's, and would have gone back to the main menu (from MJOLNIRLobby 0.51.2, [why](engine_network_drops.md#a-player-leaving-drops-another-the-hosts-endpoint)) |
| `net: Party not pumped for 1.3 s (a hitch or a load); quiet times leave it out` | a stall of 0.5 s or more | messages are timed when the game takes them from Party, so a stall is taken out of the quiet times rather than read as everyone going quiet |
| `net: game ping: devnull9090 0 ms, venushellstrom 236 ms` | every 10 s of a match with others | each player's ping as the game measures it (`PlayerState.CompressedPing`, kept in steps of 4 ms; the host's own reads 0). It follows lag as it happens, where Party's "avg rtt" does not. From MJOLNIRLobby's Lua (`Live.logPings`) through `mjolnir_net_note`, at most one line in 5 s |

Things to know when reading them:

- **"avg rtt" is Party's own slow average.** On two PCs on 2026-11-30 it
  stayed at 8 ms through a minute of 200 ms added lag. It read 210 ms on a
  connection made under that lag, and took more than a minute to come back
  down. It tells a far peer from a near one, but not a spike. Gaps in
  `in … msgs` and the quiet lines show a spike.
- **A host loading a match went quiet for about 2 s** on the fast dev PC,
  under the 3 s threshold. A slower host can go past it: a quiet spell right
  as a match starts is most likely the host loading. A new endpoint's pauses
  in its first 10 s don't count, because a join's handshake pauses for about
  3 s.
- **A device that sends little is never "quiet":** another joiner's device,
  as seen from a joiner, sends nothing when only the host talks to everyone.
- **Quiet means the whole device.** At a normal match end the simulation
  closes its channel on purpose, with `reason 10` or `reason 14` on either
  side (both seen, 2026-11-30). That channel's endpoint then stays silent
  through the post-game, about 27 s, while the device's other endpoint keeps
  talking. So a close at a match end is normal, and quiet lines count only a
  device with nothing on any endpoint. Two match ends with these lines gave
  no quiet lines on either PC.
- **What one hard drop looks like** (PC 3's game killed mid-match on
  2026-11-30, from the host's log):
  1. `lobby: remove member` comes first.
  2. Then `close: … reason 9` and a snapshot showing the peer last heard
     0.61 s before.
  3. Quiet lines follow, while the simulation retries with
     `close: … state 3 reason 4` every 2–3 s.
  4. Party's `RemoteDeviceLeftNetwork` comes 7.9 s after the peer was last
     heard.

  A connection that was getting worse would instead show retries, drops,
  queued or timed-out sends and short quiet spells in the minutes before.
- **What a host dropping looks like from a joiner** (PC 1's game killed
  mid-match twice, from PC 3's log):
  1. Quiet lines for the host start at 3 s.
  2. In the first run, at 11 s Party retried 46 of its 66 packets, and at
     13 s it moved the dead peer to its relay (`now a relay connection`).
  3. Party's `RemoteDeviceLeftNetwork` came 21.8 s after the host was last
     heard in the first run and 9.5 s in the second. The joiner left the
     lobby at the same moment.
  4. The simulation then closed its channel with `reason 14` (ownerless),
     28 s and 16 s after the host was last heard.
- **Party's counters can start again** (the network's did at that move to
  the relay); a window then counts from zero.
- **On one LAN Party connected directly** (`direct connection`), not through
  its relay. Every run so far was on one LAN. Whether players on different
  networks get `relay` or `direct` is not known yet: the first playtest log's
  `net: peer N:` lines will say.

- **The reasons, and where each is set,** are in
  [Network drops](engine_network_drops.md). Seen on game copies on one PC
  (2026-12-02): a client's game killed gives the host `close … reason 9`,
  then `view … killed … reason 1`; a client leaving gives the host
  `view … killed … reason 6` and `close … reason 14`; the host leaving gives
  each client `view … killed … reason 6` and `close … reason 17`.

The lines add about 0.3 MB an hour with seven players. A check costs the
game about 0.5 ms every 10 s, nearly all of it the log write (PC 3, with
Defender on: 0.40–0.58 ms, Party's part 0.03–0.05 ms). The worst so far is
logged as `net: a check for N devices took … ms`.

## Hub API

`hub/src/lib/api/logs.ts`. All under `/api/v1` with the launcher's paired key.
Any valid key will do, as for crash reports. Each key has an hourly budget: 6
announcements and 12 uploads (admins have none).

### `POST /log-reports`

```json
{
  "note": "Everyone dropped at about 5:54 PM in Hang 'Em High.",
  "launcher_version": "0.26.0",
  "file_count": 32,
  "raw_bytes": 37006457,
  "utc_offset_minutes": -360,
  "sent_local": "2026-11-29 14:05:10 America/Chicago",
  "bundle_bytes": 2578043,
  "bundle_sha256": "<hex>"
}
```

- `note` (2000 characters), `launcher_version` and `sent_local` are cut to
  length rather than refused.
- `utc_offset_minutes` is east positive, -840 to 840.

Answers `201`:

```json
{ "id": "<report id>", "bundle_upload": { "method": "PUT", "url": "/log-reports/<id>/bundle", "max_bytes": 67108864 } }
```

### `PUT /log-reports/{id}/bundle`

- **Body:** the zip, `Content-Type: application/zip`, at most 64 MiB.
- **Refusals:** only the report's owner may upload (anyone else gets `404`).
  `400` when the body is not a zip or its SHA-256 is not `bundle_sha256`.
- **Success:** `200 {sha256, bytes}`. A second upload of a stored report
  answers `200` without storing or mailing again.

### Reading them (admins)

- `GET /admin/log-reports?limit=&before=`: newest first. Each report has
  the sender (`name`, `username`), their note, clock, file count, sizes and
  whether the zip arrived. `before` takes a `created_at` to page back.
- `GET /admin/log-reports/{id}/bundle`: the zip, named
  `logs-<username>-<date>-<id>.zip`.

Admins only, not moderators. The page is the Logs tab of `/moderation`
(`/moderation#logs`).

### Storage

A `log_reports` row per send (migration 0029), and the zip in R2 PRIVATE_BUCKET
(`mjolnir-private`) under `logs/<id>/bundle.zip`. Nothing serves that bucket directly.

Each new report sweeps up to 50 reports older than 90 days, rows and
objects. As for crashes, set an R2 lifecycle rule on the `logs/` prefix
(about 100 days) as a backstop:

    wrangler r2 bucket lifecycle add mjolnir-private logs-expiry logs/ --expire-days 100

## The admins' email

**When:** once a zip is stored, the hub mails the admins through the Worker's
`send_email` binding (`EMAIL`, Cloudflare Email Service; `wrangler.jsonc`).
The code is in `hub/src/lib/api/notify.ts`.

**What the mail holds:**
- the sender's hub name;
- the file count and sizes;
- their clock;
- their note, as plain text;
- a link to `/moderation#logs`.

The mail is text only, so a note cannot become markup. Names are flattened to
one line, so they cannot add mail headers. `notified_at` records the send, so
a report is mailed once.

**Recipients** are the `ADMIN_NOTIFY_EMAILS` Worker secret, comma separated.
`deploy-hub.yml` uploads it from the repository secret of the same name.
Addresses are never written in the repository.

**The sender** is `NOTIFY_FROM` (`hub@mjolnircore.com`), on the domain sending
is set up for.

**When no mail goes:**
- without the binding (local `next dev` connects it only with
  `MJ_REMOTE_BINDINGS=1`);
- without recipients;
- when the send fails.

In each case the upload still succeeds. The Logs tab is the record either
way.

## Shipping

1. Apply migration 0029 to production first. It only adds a table, and
   `deploy-hub.yml` does not run migrations, so the routes would fail until it
   is in. Run `pnpm --dir hub db:migrate:prod`.
2. Set the `ADMIN_NOTIFY_EMAILS` repository secret. The next deploy uploads
   it.
3. Merge; the hub deploys from main. It is the first deploy with the `EMAIL`
   binding, so watch it.
4. Add the R2 lifecycle rule for `logs/`.
5. Release the launcher after an in-game test.

A launcher released before the hub has the route gets `404`. The dialog then
says "This hub does not take developer logs yet."

## Testing locally

- **Hub routes:** `pnpm --dir hub exec tsx scripts/test-log-reports.mts`
  drives the real routes against every migration, with a stand-in R2 bucket and
  `EMAIL` binding.
- **Launcher unit tests:** `cargo test --lib devlogs` in
  `apps/launcher/src-tauri`. They cover the allow-list, tails, masking,
  `report.json`, and the requests against a stand-in hub.
- **This PC's real logs:** `cargo test --lib real_logs -- --ignored --nocapture`
  zips them and checks no user name or key is left. To send them to a local
  hub too:
  1. Run `pnpm db:migrate`.
  2. Seed a user and an API key into the local D1.
  3. Run `pnpm dev`.
  4. Rerun the test with these two variables set:

     ```bash
     MJOLNIR_LOGS_HUB=http://localhost:3000/api/v1 MJOLNIR_LOGS_KEY=mjc_... cargo test --lib real_logs -- --ignored --nocapture
     ```
