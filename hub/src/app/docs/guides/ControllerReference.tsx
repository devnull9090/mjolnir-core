"use client";

import { useState } from "react";

// Every highlighted control has a text equivalent in the action list.
const directions = ["Up", "Right", "Down", "Left"] as const;
type Direction = (typeof directions)[number];
type Key = Direction | "A" | "B" | "X" | "Y" | "View" | "LB" | "RB" | "LT" | "RT" | "LS" | "RS";
type Shortcut = Key | `View + ${Direction | "RS" | "X"}`;

function Gamepad({ shortcut }: { shortcut: Shortcut }) {
  const held = shortcut.split(" + ");
  const button = (key: Key) => held.includes(key)
    ? { fill: "#ffcf67", stroke: "#ffe6ab", text: "#211708" }
    : { fill: "#182333", stroke: "#65798d", text: "#c6d2df" };

  function pill(key: Key, x: number, y: number, width: number) {
    const { fill, stroke, text } = button(key);
    return (
      <g transform={`translate(${x} ${y})`}>
        <rect x={-width / 2} y="-13" width={width} height="26" rx="10" fill={fill} stroke={stroke} strokeWidth="2" />
        <text y="5" fill={text}>{key}</text>
      </g>
    );
  }

  function circle(key: Key, x: number, y: number, radius: number) {
    const { fill, stroke, text } = button(key);
    return (
      <g key={key} transform={`translate(${x} ${y})`}>
        <circle r={radius + 4} fill="#0a0f18" />
        <circle r={radius} fill={fill} stroke={stroke} strokeWidth="2" />
        {radius > 20 && <circle r={radius - 5} fill="none" stroke={text} strokeOpacity=".35" strokeDasharray="2 3" />}
        <text y="5" fill={text}>{key}</text>
      </g>
    );
  }

  return (
    <svg aria-hidden="true" viewBox="0 0 480 290" className="mx-auto block w-full max-w-[445px]"
      fontSize="16" fontWeight="700" textAnchor="middle">
      <defs>
        <linearGradient id="pad-shell" x2="0" y2="1">
          <stop stopColor="#38495e" />
          <stop offset=".58" stopColor="#233044" />
          <stop offset="1" stopColor="#141e2e" />
        </linearGradient>
      </defs>
      {pill("LT", 107, 20, 52)}
      {pill("RT", 373, 20, 52)}
      <path d="M145 52 Q110 33 77 53 C43 73 20 166 16 232 C13 284 48 297 81 262
        L128 211 Q138 200 158 206 Q240 225 322 206 Q342 200 352 211 L399 262
        C432 297 467 284 464 232 C460 166 437 73 403 53 Q370 33 335 52
        Q240 66 145 52Z" fill="url(#pad-shell)" stroke="#63788d" strokeWidth="2" />
      <path d="M31 259 Q46 175 101 165 L129 209 M449 259 Q434 186 388 173 L351 209"
        fill="none" stroke="#485971" strokeWidth="1.5" />
      {pill("LB", 107, 50, 76)}
      {pill("RB", 373, 50, 76)}
      {pill("View", 191, 111, 60)}
      <rect x="271" y="99" width="34" height="24" rx="10" fill="#182333" stroke="#65798d" strokeWidth="2" />
      <path d="M280 106h16m-16 5h16m-16 5h16" stroke="#c6d2df" strokeWidth="2" />
      <circle cx="240" cy="81" r="14" fill="#131f2e" stroke="#53657e" strokeWidth="2" />
      <circle cx="240" cy="81" r="5" fill="#8195ab" />
      {circle("LS", 109, 115, 31)}
      {circle("RS", 298, 174, 31)}
      <g transform="translate(180 171)">
        <circle r="43" fill="#0a0f18" />
        {directions.map((key, i) => {
          const { fill, stroke, text } = button(key);
          return (
            <g key={key} transform={`rotate(${90 * i})`}>
              <path d="M0 -3 L-11 -14 V-33 Q-11 -37 -7 -37 H7 Q11 -37 11 -33 V-14Z"
                fill={fill} stroke={stroke} strokeWidth="1.5" />
              <path d="M0 -30 L6 -21 H-6Z" fill={text} />
            </g>
          );
        })}
      </g>
      {circle("Y", 371, 89, 16)}
      {circle("X", 333, 125, 16)}
      {circle("B", 409, 125, 16)}
      {circle("A", 371, 161, 16)}
    </svg>
  );
}

type Action = [action: string, buttons: Shortcut, keyboard: string, detail: string];

const contexts: Record<string, Action[]> = {
  Match: [
    ["All chat", "View + Left", "T or Home", "Hold View and tap D-pad Left. Release both buttons before typing."],
    ["Team chat", "View + Right", "Y", "In a team game, hold View and tap D-pad Right. Check the channel before sending."],
    ["Scoreboard", "View", "Hold Tab", "Hold View to see standings. Release to return to play."],
    ["Tactical map", "View + Up", "M", "In Pelican Warfare, hold View and tap D-pad Up to open or close the map."],
    ["Sound mixer", "View + Down", "/sounds in chat", "With the map closed, hold View and tap D-pad Down. Use B to save and close."],
    ["Map zoom", "View + Down", "N", "With the Warfare map open, cycle between the overview, 2× and 4×."],
    ["Leave the podium", "A", "Enter or Space", "After a match, ask to go on to the vote. It follows at once when everyone has asked."],
  ],
  Menus: [
    ["Open mod panel", "Right", "Ctrl+M", "Highlight Multiplayer or Firefight, then press D-pad Right. Press Left to return."],
    ["Select", "A", "Enter or click", "Move the cyan highlight with the D-pad or left stick. Press A to select."],
    ["Go back", "B", "Esc", "Close the top panel first. Release B before going back another level."],
    ["Next section", "RB", "Page Down", "Jump to the next section. LB or Page Up moves to the previous one."],
    ["Player card", "X", "F1 or right-click", "Focus a player in the lobby roster, then press X to open the card."],
    ["Edit text", "Y", "Type or paste", "Edit a search, join code or report. RB keeps the text. B restores the previous value."],
  ],
  Chat: [
    ["Type a letter", "A", "Type the character", "Move with the D-pad or left stick. The slash is at the end of the third row."],
    ["Erase", "X", "Backspace", "Erase the last character. Tap again to remove another."],
    ["Space", "Y", "Space", "Add a space to the message."],
    ["Change case", "LS", "Shift or Caps Lock", "Click the left stick to switch between upper and lower case."],
    ["Complete", "LB", "Tab", "Complete a slash command or player name in chat."],
    ["Send", "RB", "Enter", "Send the message to the displayed channel. B or Esc cancels the draft."],
  ],
  Forge: [
    ["Open Inspector", "X", "M", "As the Monitor, press X for properties or tools. Press Y inside the Inspector to open Create."],
    ["Monitor mode", "Up", "B", "Press D-pad Up to switch between Monitor and Spartan."],
    ["Grab or drop", "RT", "V", "Aim at a piece and pull the right trigger. Pull again to drop it."],
    ["Change physics", "LB", "F3", "Aim at a piece with empty hands. When holding one, LB brings it closer."],
    ["Duplicate", "RB", "N", "Aim at a piece with empty hands. When holding one, RB moves it farther away."],
    ["Delete object", "Y", "Delete", "Y deletes a held or targeted piece. In Hybrid it opens Create only with empty hands and no target."],
  ],
  Theater: [
    ["Pause or resume", "A", "P or Space", "During playback, press A to pause. Press it again to resume."],
    ["Previous bookmark", "LB", "[", "Jump back to the previous highlight."],
    ["Next bookmark", "RB", "]", "Jump ahead to the next highlight."],
    ["Change camera", "Y", "F6", "Cycle through the playback cameras."],
    ["Toggle HUD", "X", "H", "Hide the playback overlay. Press X to show it again."],
    ["Share film", "View + X", "F7", "In a menu this only focuses Share. During playback, repeat within four seconds to share publicly."],
  ],
  FlyCam: [
    ["Start FlyCam", "View + RS", "F8", "With one local player, hold View and press in the right stick for half a second. Release both."],
    ["Climb", "RT", "Space or E", "Squeeze the right trigger to rise. Use the sticks to move and look."],
    ["Descend", "LT", "C or Q", "Squeeze the left trigger to move down."],
    ["Shot list", "View", "Hold Tab or pin with F6", "Use the D-pad to select a shot. A jumps there, Y flies there and X saves the view."],
    ["Toggle HUD", "Y", "F7", "With the shot list closed, press Y to hide or restore the HUD."],
    ["Exit FlyCam", "B", "F8", "Close the shot list first. Press B in flight to return to your player."],
  ],
};

export function ControllerReference() {
  const [mode, setMode] = useState("Match");
  const [index, setIndex] = useState(0);
  const actions = contexts[mode];
  const [label, shortcut, keyboard, detail] = actions[index];

  return (
    <section aria-label="Controller reference" className="mb-8 overflow-hidden rounded-lg border border-border-bright bg-surface">
      <fieldset className="grid grid-cols-3 gap-px bg-border sm:grid-cols-6">
        <legend className="sr-only">Choose a mode</legend>
        {Object.keys(contexts).map((name) => (
          <label key={name} className="cursor-pointer">
            <input className="peer sr-only" type="radio" name="controller-mode" checked={name === mode}
              value={name} onChange={() => { setMode(name); setIndex(0); }} />
            <span className="block bg-surface-raised py-3 text-center text-sm font-semibold text-silver hover:text-white peer-checked:bg-gold peer-checked:text-black peer-focus-visible:outline-2 peer-focus-visible:-outline-offset-4 peer-focus-visible:outline-current">
              {name}
            </span>
          </label>
        ))}
      </fieldset>
      <div className="grid items-center gap-4 p-4 sm:grid-cols-[1.1fr_1fr] sm:p-5">
        <div>
          <Gamepad shortcut={shortcut} />
          <p aria-hidden className="mt-2 text-center text-xs text-silver">Choose an action to highlight its buttons.</p>
        </div>
        <fieldset className="grid gap-1">
          <legend className="sr-only">Choose an action in {mode}</legend>
          {actions.map(([name, buttons], i) => (
            <label key={name} className="cursor-pointer">
              <input type="radio" name="controller-action" className="peer sr-only"
                checked={i === index} value={name} onChange={() => setIndex(i)} />
              <span className="flex min-h-11 items-center justify-between gap-2 rounded border border-transparent px-3 py-2 text-sm text-silver hover:bg-surface-raised peer-checked:border-gold/70 peer-checked:bg-gold/10 peer-checked:text-gold peer-focus-visible:outline-2 peer-focus-visible:outline-gold">
                <span className="font-semibold">{name}</span>
                <span className="shrink-0 font-mono text-xs font-semibold">{buttons}</span>
              </span>
            </label>
          ))}
        </fieldset>
      </div>
      <div aria-live="polite" aria-atomic="true" className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 border-t border-border-bright bg-surface-raised px-5 py-4">
        <div className="min-w-0 flex-[1_1_18rem]">
          <h2 className="font-bold text-foreground">{label}</h2>
          <p className="mt-1 text-sm leading-6 text-silver">{detail}</p>
        </div>
        <div className="text-sm">
          <span className="block text-xs text-text-muted">Keyboard</span>
          <span className="mt-1 block font-semibold text-foreground">{keyboard}</span>
        </div>
      </div>
    </section>
  );
}
