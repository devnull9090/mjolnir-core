# Making Your First Mod

**Goal:** turn a tag edit into a mod on the hub that anyone can install, rate and play
**Time:** about fifteen minutes once the Tag Editor is installed
**You need:** the MJOLNIR Tag Editor (installed from the launcher's Tools tab), and a
[mjolnircore.com](https://mjolnircore.com) account (Discord sign-in) if you want to publish

This is the whole path — edit, test in game, publish — without leaving the Tag Editor.
The [getting started guide](getting_started.md) walks the same road with the command-line
tools; you do not need any of that here.

## What a mod is

A mod is a **recipe**: which tags change, which fields, and what they become. The Tag
Editor keeps that recipe in a folder you choose — the *mod project* — as two small JSON
files you can read, diff and put in git, plus any images and scripts it replaces:

```
mod.json       what the mod is: name, slug, version, summary
edits.json     what it changes: one entry per edited field
textures/      replacement images, one PNG per swapped texture
scripts/       replacement scenario scripts, as .hsc files
README.md      yours to write; it ships with the mod
build/         baked containers and the .mjolnir archive (generated)
```

Because the recipe names tags and fields rather than byte offsets, it survives game
updates: the editor re-applies it against whatever your installation ships and tells you
if anything no longer lines up.

## 1. Start a mod

Open the Tag Editor and switch the left panel to the **mod** tab. Click **New mod…**,
give it a name (the hub address — the *slug* — fills itself in), and choose an empty
folder to keep it in.

Any edits you had already made carry over into the new mod, so it is fine to experiment
first and decide it is a mod later.

The project autosaves on every edit, and reopens automatically the next time you launch
the editor.

## 2. Edit tags

Browse to a tag and change values the way the [tag editing guide](tag_editing_guide.md)
describes: click, type, Enter. Ammunition counts, damage, physics, projectile speeds —
anything with a fixed-width value edits cleanly and works in game.

Every accepted edit lands in the mod panel's **Changes** list, shown as
`shipped value → your value` with a revert button per line. That list *is* your mod.

**Textures** go in a mod too: open one, click **Replace…** and pick a PNG. The swap lands in
the change list and ships with the mod (see [the texture swapping guide](texture_swapping.md);
BC7 and BC6H textures cannot be written yet). To add a tag rather than change one, right-click
a tag and choose **New Tag From This…**, which copies it into the mod under a new path.

Two things to know:

- **Stick to values the game already knows.** Numbers are always safe, and so are tag
  references that point at other shipped tags — even ones that change the payload's length
  (that path is verified in game; ask the assault rifle that fires needler shards). The
  exception is **string id** fields: text the game has never seen makes it reject the whole
  tag, and the object simply vanishes in game. The editor carries the game's string-id
  registry and refuses a name outside it; ticking **allow unregistered string ids** in the mod
  panel lets a test or an export through anyway, but never a publish. A registered name still
  earns a warning, so always test in game before sharing.
- If a game update removes a tag or field you edited, the change list flags it **missing**
  and export refuses until you revert it. Your mod never silently ships half its recipe.

## 3. Test it in game

Click **Test in game**. The editor bakes your recipe into an override container, verifies
it by reading it back the way the game would, and installs it into your Paks folder
(files named `pakchunk999-MJOLNIRDEV-…`, which override the shipped game). If a mod installed
from the hub changes the same tag, the hub's copy wins: disable that mod in the launcher while
you test, or check with `mjolnir dev list`, which names a test install that is losing.

Launch the game and look at your change. When you are done, **Remove test install** puts
your installation back exactly as it was — those files are the only thing the editor ever
writes there.

Edited more? **Update test install** re-bakes and replaces it. (Close the game first;
Windows will not let files it holds open be replaced.)

### Tuning a number without the restart

Deciding *what* a value should be is a lot of bake-restart-walk-back-to-the-fight. **Live mode**
skips it: flip the **live** toggle in the tag header and every accepted edit is written into the
running game as well as into your mod, taking effect immediately.

It changes nothing on disk and is gone at the next launch — your mod project stays the record of
what the edit is, so this is for *finding* the number, not for shipping it. Fixed-width fields
go live, and so do a `string id` the running game has registered and a tag reference to another
loaded tag; anything else that resizes the payload (a string, a block element) still needs a
bake. The tag has to be loaded. The editor finds it through the game's own tag table, so even
the first edit is instant; where that table cannot be read, the first edit to a tag sweeps memory
for it (about fifteen seconds) and every edit after that is instant. See
[the tag editing guide](tag_editing_guide.md#part-3-changing-a-value-in-the-running-game).

## 4. Share it

**Export .mjolnir archive** writes `build/<slug>-<version>.mjolnir` — a zip holding the
manifest and the baked containers, in exactly the format the hub validates
([the spec](mjolnir_format.md)). Anyone can install that file's published version through
the launcher's **Browse Hub** page.

A baked container includes data derived from the game's own tags. Share it through
the Hub or with people who own the game. If you share a recipe separately, check
`mod.json` and `edits.json` for local paths, personal names and notes first.

### Before you upload

- Import from a project folder and use relative paths. Clear author fields and
  private notes in your editor, then export a fresh copy. Renaming the archive
  leaves the metadata inside it unchanged.
- Review screenshots at full size and listen to recordings. Crop out chat, file
  paths and notifications. Remove private conversations before uploading.
- Keep crash dumps, debug files and logs out of your release. Check the title,
  description and change notes for anything you want to keep private.

The Hub removes supported screenshot metadata and checks uploads for local paths
and account information. It cannot tell whose face or voice appears in a clip.
If the privacy check stops a release, fix the source and rebuild with the current
editor. The Hub checks the new signed archive before publishing it.

## 5. Publish to the hub

Publishing runs from the mod panel's **Publish** section:

1. **Link your hub account** (first time only). Click **Link hub account**: the editor
   shows a short code and opens mjolnircore.com, where you approve it while signed in.
   The page lists what you are granting — publishing included — so approve only the code
   your own editor is showing right now. The editor never sees your Discord password, and
   the key it receives is stored on your machine only. (Prefer to mint a key yourself?
   *paste a key instead* takes one with the `mods:write` scope.)
2. Optionally write a changelog for this version.
3. Click **Publish**. The editor bakes a fresh archive, **signs it with this device's
   key** (created and registered to your account automatically on first publish — you'll
   see it listed on your account page), uploads it, and the hub scans it — checking the
   zip layout, the manifest, every container, and the signature — then indexes which
   chunks your mod overrides so conflicts with other mods are visible on its page.

The signature is what lets everyone downstream prove your release is really yours and
untouched: the hub checks it at upload, players' launchers check it again at install,
and your mod page shows the release as **author-signed**. The private key never leaves
your machine; a second computer just gets its own key. If a key ever leaks or a device
is lost, revoke it from your account page.

The verdict comes back into the panel: **published**, with a link to your mod's page — or
**rejected**, with the scanner's findings telling you exactly what to fix.

To ship an update: bump the **version** in the mod panel (each version publishes once),
make your changes, publish again. Players see the update in their launcher.

## Where this is going

- **Recipe distribution**: because mods are authored as recipes, the hub will eventually
  ship the recipe itself and let each player's launcher bake it locally against their own
  installation — smaller downloads, cleaner updates, and no game bytes in the archive.

Questions, or something in this guide did not match what you saw? Say so on the Discord —
this path is new and reports make it better.
