import { t } from "../i18n";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ActionButton, useHub } from "@mjolnir/hub-kit";
import { HUB_SITE } from "../hub/client";
import DevLogsDialog from "./DevLogsDialog";

/**
 * Who the launcher is signed in as, and how to change that. In the header on
 * every view: the game's public games read the same sign-in, so it is not a
 * Browse Hub detail.
 *
 * Signed in, the header shows only the avatar and name; keys and sign-out sit
 * in a menu behind it, so the header is not a row of small links. The menu
 * also sends the game's logs to the developers (DevLogsDialog), which needs
 * the sign-in.
 */
export default function AccountChip() {
  const { user, ready, signIn, signOut, openUrl, openProfile, refreshUser } = useHub();
  const [open, setOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [sendingLogs, setSendingLogs] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  // "Refresh from Discord" is a fresh Discord sign-in on the website (the hub
  // keeps no Discord token to ask with), which rewrites the hub's name and
  // avatar. When the player comes back to the launcher, re-read the account
  // and the cached copy in hub_auth.json. Listens only while a refresh is
  // pending, for ten minutes at most.
  useEffect(() => {
    if (!refreshing) return;
    // The native window's focus event, not the DOM's: WebView2 does not
    // always pass an OS-level focus change on to the page.
    let unlisten: (() => void) | undefined;
    let live = true;
    void getCurrentWindow()
      .onFocusChanged(({ payload: focused }) => {
        if (!focused) return;
        invoke("hub_refresh_user")
          .catch(console.error)
          .finally(refreshUser);
      })
      .then((fn) => {
        if (live) unlisten = fn;
        else fn();
      });
    const stop = setTimeout(() => setRefreshing(false), 10 * 60 * 1000);
    return () => {
      live = false;
      unlisten?.();
      clearTimeout(stop);
    };
  }, [refreshing, refreshUser]);

  // Close on a click anywhere else, or on Escape.
  useEffect(() => {
    if (!open) return;
    const onPointer = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  if (!ready) return <div className="w-24 h-8" />;

  if (!user) {
    return (
      <ActionButton size="sm" onClick={signIn} title={t("shell.account.sign_in_info", "Needed for public multiplayer games, ratings and comments")}>
        {t("shell.account.sign_in", "Sign in to the Hub")}
      </ActionButton>
    );
  }

  const name = user.display_name ?? user.username;

  return (
    <div ref={root} className="relative">
      <button
        onClick={() => setOpen((o) => !o)}
        aria-haspopup="menu"
        aria-expanded={open}
        className={`flex items-center gap-2 pl-1 pr-2 py-1 rounded-full border transition-colors duration-150 cursor-pointer
          ${open
            ? "bg-surface-card border-border-subtle"
            : "border-transparent hover:bg-surface-card hover:border-border-subtle"}`}
      >
        {user.avatar_url ? (
          <img src={user.avatar_url} alt="" className="w-6 h-6 rounded-full" />
        ) : (
          <span className="w-6 h-6 rounded-full bg-surface-hover flex items-center justify-center text-xs font-semibold text-text-secondary">
            {name.charAt(0).toUpperCase()}
          </span>
        )}
        <span className="text-sm max-w-32 truncate">{name}</span>
        <svg
          className={`w-3.5 h-3.5 text-text-secondary transition-transform duration-150 ${open ? "rotate-180" : ""}`}
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={2} d="M19 9l-7 7-7-7" />
        </svg>
      </button>

      {open && (
        <div
          role="menu"
          className="launcher-view absolute right-0 top-full mt-2 w-56 max-h-[calc(100dvh-5rem)] overflow-y-auto z-50 rounded-xl border border-border-subtle bg-surface-card shadow-xl shadow-black/50 py-1"
        >
          <div className="px-3 py-2 border-b border-border-subtle/60">
            <p className="text-sm text-text-primary [overflow-wrap:anywhere]">{name}</p>
            <p className="text-xs text-text-secondary [overflow-wrap:anywhere]">{t("shell.account.signed_in", "Signed in to the Hub as @{username}", { username: user.username })}</p>
          </div>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              openProfile?.(user.id);
            }}
            title={t("shell.account.public", "See your public profile, and edit your bio and links")}
            className="w-full text-left px-3 py-2 text-sm text-text-secondary hover:text-text-primary hover:bg-surface-hover cursor-pointer"
          >
            {t("shell.account.profile", "Your profile")}
          </button>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              setRefreshing(true);
              openUrl(`${HUB_SITE}/api/v1/auth/discord?next=/account`);
            }}
            title={t("shell.account.refresh_info", "Changed your Discord name or avatar? Sign in with Discord again in your browser to update it here and in game")}
            className="w-full flex items-center justify-between px-3 py-2 text-sm text-text-secondary hover:text-text-primary hover:bg-surface-hover cursor-pointer"
          >
            {t("shell.account.refresh", "Refresh from Discord")}
            <span aria-hidden className="text-xs">↗</span>
          </button>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              openUrl(`${HUB_SITE}/account/keys`);
            }}
            title={t("shell.account.manage", "Manage or revoke this launcher's access")}
            className="w-full flex items-center justify-between px-3 py-2 text-sm text-text-secondary hover:text-text-primary hover:bg-surface-hover cursor-pointer"
          >
            {t("shell.account.keys", "Manage keys")}
            <span aria-hidden className="text-xs">↗</span>
          </button>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              setSendingLogs(true);
            }}
            title={t("shell.account.send", "Zip your game's MJOLNIR logs and send them to the developers, to help fix a bug")}
            className="w-full text-left px-3 py-2 text-sm text-text-secondary hover:text-text-primary hover:bg-surface-hover cursor-pointer"
          >
            {t("shell.account.logs", "Send developer logs")}
          </button>
          <button
            role="menuitem"
            onClick={() => {
              setOpen(false);
              signOut();
            }}
            title={t("shell.account.forget", "Forget this account on this machine")}
            className="w-full text-left px-3 py-2 text-sm text-text-secondary hover:text-accent-red hover:bg-surface-hover cursor-pointer"
          >
            {t("shell.account.sign_out", "Sign out")}
          </button>
        </div>
      )}
      {sendingLogs && <DevLogsDialog onClose={() => setSendingLogs(false)} />}
    </div>
  );
}
