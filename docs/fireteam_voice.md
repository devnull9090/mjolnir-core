# Fireteam voice chat

MJOLNIR uses the game's existing PlayFab Party call. Everyone in the
fireteam can talk while choosing a map, waiting for play to start and
looking at the results. The game's voice, microphone and platform
privacy settings still apply. Keep your mic settings in mind as a match
ends, since the other team can hear you again.

## Who can hear whom

| Where you are | Who can hear you |
| --- | --- |
| Fireteam menus, lobby, shared pregame wait, Warfare warmup or results, Forge | Everyone in the call, subject to mutes and permissions |
| Team match | Teammates anywhere. Living opponents in range while you are alive |
| Free-for-all | Other living players in range while you are alive |
| Dead or respawning in a live match | Your team in a team game. Proximity is off until you respawn |

A nearby player has normal volume through **5 metres**. Volume fades
smoothly to half at **15 metres** and reaches silence at **25 metres**.
Distance includes vertical separation and follows a vehicle while you are
riding in it. Walls do not change the volume. An individual pause screen,
the scoreboard and spectator camera cannot widen the live channel.

Active voices appear with an avatar, name and **YOU**, **TEAM**,
**NEARBY** or **ALL**. YOU reflects the game's local mic indicator. It
doesn't guarantee delivery to another player. The HUD uses the
[scoreboard's cached avatar](player_identity.md#avatars), with an initial
until the picture is ready. Names use the motion tracker's proportional
type, the ammo counter's brighter tint and a thin shadow. The 9% blue
backing sits behind the text only. Very long names shorten in the middle.
When two players look identical in the game font, match the seat number
on the speaker label to the one on the scoreboard. The labels move
beside the scoreboard when it opens.

## Mute someone

You can do this without the host or the text chat box.

| Where | Keyboard | Controller |
| --- | --- | --- |
| In a match | Hold **Tab**, select a player with **Up/Down**, press **V** | Hold **View**, select with **LB/RB**, press **Y** |
| In the MJOLNIR lobby | Open the player's card and click the voice button or press **V** | Open the player's card with **A** or **X**, then press **Y** |

The selected row turns gold. **MUTED** marks someone you've silenced.
Use the same action again to unmute. In split screen the primary player
controls the shared listening preferences. The local seats and bots
cannot be selected.

Older UI packs show the shortcut as a line on the card. **V** and
**Y** work with either version.

You can also type `/mute <player>` or `/unmute <player>` in match chat.
The commands stay on your PC. A unique part of a name works. Use the
scoreboard if more than one name matches.

- **Block voice across games** uses the linked Hub account. A rename
  or a different seat does not change the block. It applies in the shared
  lobby and on the same team too. The choice takes effect locally and
  syncs to the Hub when connected.
- **Mute this match** and **Mute in this lobby** are temporary when the
  signed-in listener or a unique linked target is unavailable. They expire
  on departure or travel. They never generate a Hub count.
- **Account → Voice blocks** on the Hub lets you unblock someone who has
  already left. **Undo** restores the block. Allow about five minutes
  for an online game to refresh a change made on another device.

A voice block affects voice only. Text chat and matchmaking remain
available. Muting someone doesn't file a report. For abuse, also use
**Report player** on their card so a moderator knows what happened.

## What reaches the Hub

The signed-in listener can read their own outgoing blocks. A saved change
sends the listener's Hub ID, the other account's Hub ID and the requested
on/off state. The Hub verifies the listener against the authenticated
account. There is one current relationship per pair. Repeated writes
cannot inflate the count. An unblock removes that relationship, as does
deletion of either account.

**Moderation → Players** shows how many distinct accounts currently
block each reported player's voice. The Voice blocks table also shows
the 100 most blocked accounts, including players without reports.
Moderators see totals without the list of listeners. The totals stay off
public profiles and public report counts. They are one signal for review
and never trigger an automatic sanction.

MJOLNIR sends no voice audio, transcripts, speaker events or positions
to the Hub for this feature. The [text chat log](multiplayer_hud.md#chat)
is independent.

## How the game connects voice to players

The game already creates a Party chat control and configures its input
and output. The lobby DLL reads controls during the game's existing
Party state-change processing. No second connection or audio capture
is needed. The interface matches the
[Party 1.10.5 C SDK](https://www.nuget.org/packages/Microsoft.PlayFab.PlayFabParty.Cpp.Windows/1.10.5).
The stock text widget's connection state doesn't say whether this voice
call is connected.

- The HUD supplies unique PlayerState bindings on its normal roster
  refresh. A control first matches a replicated entity ID. When that is
  empty, a unique Blam endpoint on the control's Party network can identify
  it by owner and device. A shared device alone cannot identify two users.
  Names, list order and the host's supposed seat never choose the audio.
- The lobby already walks the fireteam panel for extra players. It passes
  the PlayerState and view model pairs to native code. In menus without
  endpoints, validated weak references expose the game's talking and mute
  state. The stock mute action is used only where the game allows it.
  An unblock leaves an existing manual mute intact.
- In play the native mixer samples at most 20 times per second, plus
  immediate refreshes on state changes. It uses the
  [simulation roster](lua_native_audit.md#3-player-roster-from-the-simulation-for-the-hud).
  A spawn or live simulation seat ends the pregame wait. A missing reader
  has an eight-second startup limit. Ambiguous live bindings and stale
  positions cannot give an opponent full voice.
- Each listener's normal volume is multiplied by the distance gain.
  Silence removes audio permissions in both directions for that pair. Restoring a
  channel uses the game's most recent permissions and volume, including
  zero. Both peers must allow transmission, as described in Microsoft's
  [Party chat permission guide](https://learn.microsoft.com/en-us/gaming/playfab/community/voice-communications/concepts-chat-permissions-and-muting).
  Text permissions are preserved. A brief 180 ms hold bridges gaps in
  speech and clears on a mute, range exit or identity change.
- The HUD reads four speaker masks. Only changes need new labels.
  The Lobby uses the existing asynchronous Hub client for preference
  changes. The listener's cache in
  `%LOCALAPPDATA%\Meteorite\Saved\mjolnir_voice_<account-id>.txt`
  also holds unsent changes for retry after a restart.

## Checking a build

Use `mjolnir_voice` in the game console for the mode, control matches
and error totals. `mjolnir_voice preview` draws four example speakers for
ten seconds without playing or transmitting audio. A preview by itself
cannot verify another player's microphone.

Build the Lobby DLL and install the matching Core, Lobby and HUD scripts
together. Rebuild [chunk 984](custom_ui.md) for the clickable voice button.
The Hub needs D1 migration `0038_voice_blocks.sql` before
the updated API runs. The game uses `GET` and `POST /players/voice-blocks`
with the existing launcher scope `lobbies:write`. The moderator summary is
`GET /moderation/voice-blocks`. All routes are under `/api/v1`.

Run `native/lobby/test-voice.ps1`, `lua tools/tests/test_voice.lua`,
`lua tools/tests/test_voice_blocks.lua` and the Hub's `pnpm test` for the
offline checks. For a listening test, use two approved, matching builds
in a private fireteam. Check both directions on the same team, on opposite
teams at 5, 15 and 25 metres, during respawn, after travel and back in the
lobby. Repeat after blocking, restarting and unblocking. Confirm a prior
manual mute and zero volume survive each transition.
