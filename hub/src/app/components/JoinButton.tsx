/**
 * Links that hand off to the desktop launcher through its `mjolnir://`
 * scheme (docs/map_distribution.md): `mjolnir://join/<lobby id>`,
 * `mjolnir://map/<CODE>` and `mjolnir://mod/<slug>`. Launcher 0.13.0 and
 * newer register the scheme; on an older install, or none, the browser
 * simply has nowhere to send it, so every one of these says what it opens.
 *
 * Plain anchors rather than next/link: the router has no business with a
 * custom scheme.
 */
import { LogIn } from "lucide-react";

export const LAUNCHER_LINK_TITLE = "Opens the MJOLNIR launcher (0.13.0 or newer)";

/**
 * Join a game by its lobby id: the launcher starts the game and joins it.
 * `large` is the one button of a share page (/join/<code>).
 */
export function JoinButton({
  lobbyId,
  full = false,
  size = "small",
}: {
  lobbyId: string;
  full?: boolean;
  size?: "small" | "large";
}) {
  const large = size === "large";
  const shape = large
    ? "inline-flex min-h-12 items-center gap-2 px-6 rounded-xl text-base font-bold whitespace-nowrap"
    : "inline-flex min-h-9 items-center gap-1.5 px-3 rounded-lg text-sm font-semibold whitespace-nowrap";
  const icon = large ? "w-4 h-4" : "w-3.5 h-3.5";
  if (full) {
    return (
      <span
        aria-disabled="true"
        title="This game is full."
        className={`${shape} border border-border text-text-dim cursor-not-allowed`}
      >
        <LogIn aria-hidden className={icon} />
        Full
      </span>
    );
  }
  return (
    <a
      href={`mjolnir://join/${encodeURIComponent(lobbyId)}`}
      title={`${LAUNCHER_LINK_TITLE} and joins this game.`}
      className={`${shape} ${large ? "bg-gold text-background hover:brightness-110" : "bg-gold/10 text-gold hover:bg-gold/20"} transition-all`}
    >
      <LogIn aria-hidden className={icon} />
      {large ? "Join game" : "Join"}
    </a>
  );
}
