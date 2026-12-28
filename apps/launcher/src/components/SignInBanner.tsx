import { plural, t } from "../i18n";
/**
 * The launcher's hub sign-in, checked at startup and after every sign-in.
 *
 * The game reads the same sign-in for public multiplayer games: listing a
 * game needs `lobbies:write`, and finding one needs any working key
 * (docs/multiplayer_servers.md). A key that is missing, expired, revoked or
 * too old to list games still lets the launcher install mods, so nothing
 * here blocks; it says what is wrong, once, with the button that fixes it.
 *
 * A key that only lacks `looks:write` is a good sign-in (state "ok"): it is
 * said once that sharing a look needs a new one, and "Not now" is remembered.
 *
 * The check runs in Rust (`hub_session_check`), with the key, against
 * /account/me. When the hub cannot be reached the banner stays quiet.
 */
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useHub } from "@mjolnir/hub-kit";

interface HubSession {
  state: "signed_out" | "ok" | "expired" | "missing_scope" | "offline";
  expires_at: string | null;
  missing_scopes: string[];
}

/** A sign-in this close to expiring gets a reminder. */
const EXPIRY_WARNING_DAYS = 14;
/** "Not now" on the signed-out prompt, remembered per machine. */
const DISMISSED_KEY = "mjolnir.signInBanner.dismissed";

/** The same for the note about sharing looks. */
const LOOKS_DISMISSED_KEY = "mjolnir.signInBanner.looksDismissed";

function readDismissed(key: string): boolean {
  try {
    return localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

function writeDismissed(key: string) {
  try {
    localStorage.setItem(key, "1");
  } catch {
    // Private storage off: the prompt comes back next start, which is fine.
  }
}

function daysUntil(iso: string | null): number | null {
  if (!iso) return null;
  const t = Date.parse(iso);
  return Number.isNaN(t) ? null : (t - Date.now()) / 86_400_000;
}

export default function SignInBanner({ onPair }: { onPair: () => void }) {
  const { user, signIn } = useHub();
  const [session, setSession] = useState<HubSession | null>(null);
  const [dismissed, setDismissed] = useState(() => readDismissed(DISMISSED_KEY));
  const [looksDismissed, setLooksDismissed] = useState(() => readDismissed(LOOKS_DISMISSED_KEY));
  // Hidden for this run only: the warnings about a broken sign-in return next start.
  const [hidden, setHidden] = useState(false);

  // Again whenever the account is read afresh: signing in, signing out, and
  // signing in again as the same account, which is what clears a warning.
  useEffect(() => {
    let live = true;
    invoke<HubSession>("hub_session_check")
      .then((s) => {
        if (live) setSession(s);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [user]);

  if (!session || hidden) return null;

  let message: string | null = null;
  let action = t("shell.session.again", "Sign in again");
  let dismiss = () => setHidden(true);
  switch (session.state) {
    case "signed_out":
      if (dismissed) return null;
      message = t("shell.session.signed_out", "Sign in to the MJOLNIR hub to host and join public multiplayer games, rate mods and comment.");
      action = t("shell.session.sign_in", "Sign in");
      dismiss = () => {
        writeDismissed(DISMISSED_KEY);
        setDismissed(true);
      };
      break;
    case "expired":
      message = t("shell.session.expired", "Your hub sign-in has expired or was revoked. Public multiplayer games need it.");
      break;
    case "missing_scope":
      message = t("shell.session.scope", "Your hub sign-in is from before public games. Sign in again to list your games.");
      break;
    case "ok": {
      const days = daysUntil(session.expires_at);
      if (days === null || days >= EXPIRY_WARNING_DAYS) {
        if (looksDismissed || !session.missing_scopes.includes("looks:write")) return null;
        message =
          t("shell.session.looks", "Your hub sign-in is from before shared looks. Sign in again to share looks; everything else keeps working.");
        dismiss = () => {
          writeDismissed(LOOKS_DISMISSED_KEY);
          setLooksDismissed(true);
        };
        break;
      }
      message = days < 1
        ? t("shell.session.today", "Your hub sign-in expires today. Sign in again to keep public multiplayer games working.")
        : plural("shell.session.soon", Math.ceil(days),
            "Your hub sign-in expires in {count} day. Sign in again to keep public multiplayer games working.",
            "Your hub sign-in expires in {count} days. Sign in again to keep public multiplayer games working.");
      break;
    }
    default:
      return null;
  }

  return (
    <div className="notice">
      <div className="flex items-center gap-3">
        <span className="w-2 h-2 rounded-full bg-accent-blue shrink-0" />
        <span className="text-xs text-text-primary">{message}</span>
      </div>
      <div className="flex items-center gap-2 pl-5">
        <button
          onClick={() => { onPair(); signIn(); }}
          className="px-3 py-1 rounded bg-accent-blue text-surface-primary text-xs font-bold hover:brightness-110 transition-all cursor-pointer"
        >
          {action}
        </button>
        <button
          onClick={dismiss}
          className="px-2 py-1 rounded text-xs text-text-secondary hover:text-text-primary hover:bg-surface-hover transition-all cursor-pointer"
        >
          {t("shell.session.later", "Not now")}
        </button>
      </div>
    </div>
  );
}
