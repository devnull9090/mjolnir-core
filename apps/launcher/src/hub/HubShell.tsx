/**
 * Wraps the hub views in the shared provider and owns signing in.
 *
 * Signing in from a desktop app means pairing, not a password box: the
 * launcher asks the hub for a code, opens mjolnircore.com/link in the real
 * browser where the user already has a Discord session, and waits. The key
 * that comes back is stored by the Rust side and never enters this webview.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ActionButton, ErrorNote, HubProvider, Spinner, useHub } from "@mjolnir/hub-kit";

import { categoryName, formatBytes, formatCount, plural, rich, t, timeAgo, useLocale } from "../i18n";
import Dialog from "../components/Dialog";
import { hubClient } from "./client";

interface Pairing {
  user_code: string;
  verification_url: string;
  interval: number;
  expires_in: number;
}

const noPairing = "No pairing in progress";
const noKey = "Approved, but the hub sent no key. Start pairing again.";

// Only translate known launcher text from auth_start and auth_poll.
function pairingError(message: string) {
  switch (message) {
    case noPairing: return t("kit.pair.none", "No pairing in progress");
    case noKey: return t("kit.pair.no_key", "Approved, but the hub sent no key. Start pairing again.");
    case "Hub did not return a device code": return t("kit.pair.no_code", "Hub did not return a device code");
  }
  const offline = message.match(/^Cannot reach the hub: (.+)$/);
  if (offline) return t("diagnostics.hub_error", "Cannot reach the hub: {reason}", { reason: offline[1] });
  const response = message.match(/^Hub returned (\d{3}.*)$/);
  if (response) return t("kit.pair.status", "Hub returned {status}", { status: response[1] });
  return message;
}

export function HubShell({
  children,
  onOpenProfile,
}: {
  children: ReactNode;
  /** Shows a user's profile in-app; the kit links author names through it. */
  onOpenProfile: (userId: string) => void;
}) {
  const locale = useLocale();
  const text = useMemo(() => ({
    locale, t, plural, rich, categoryName, formatBytes, formatCount, timeAgo,
  }), [locale]);
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);

  return (
    <HubProvider
      client={hubClient}
      text={text}
      onSignIn={() => setOpen(true)}
      onSignOut={() => invoke("hub_sign_out")}
      onOpenUrl={(url) => {
        void openUrl(url);
      }}
      // Not `profileHref`: the launcher's views are component state, and an
      // anchor would navigate the whole webview off the app.
      openProfile={onOpenProfile}
    >
      {children}
      {open && <PairingDialog onClose={close} />}
    </HubProvider>
  );
}

function PairingDialog({ onClose }: { onClose: () => void }) {
  const { refreshUser } = useHub();
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [done, setDone] = useState(false);
  const [failure, setError] = useState<string | { reason: "denied" | "expired" } | null>(null);
  const error = failure === null ? null : typeof failure === "string" ? pairingError(failure)
    : failure.reason === "denied"
      ? t("kit.pair.denied", "The request was denied on the website.")
      : t("kit.pair.expired", "That code expired. Start again for a fresh one.");
  const active = useRef(false);
  const started = useRef(false);

  const start = useCallback(async () => {
    setError(null);
    try {
      const p = await invoke<Pairing>("hub_auth_start");
      if (!active.current) return;
      setPairing(p);
      await openUrl(p.verification_url);
    } catch (e) {
      if (active.current) setError(String(e));
    }
  }, []);

  useEffect(() => {
    // React runs effects twice in development; one handshake is enough.
    active.current = true;
    if (!started.current) {
      started.current = true;
      void start();
    }
    return () => { active.current = false; };
  }, [start]);

  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(onClose, 1200);
    return () => clearTimeout(timer);
  }, [done, onClose]);

  // Poll for the approval. The hub tells us how often it wants to be asked.
  useEffect(() => {
    if (!pairing) return;
    let live = true;
    let polling = false;
    const timer = setInterval(
      async () => {
        if (polling) return;
        polling = true;
        try {
          const res = await invoke<{ status: string }>("hub_auth_poll");
          if (!live) return;
          if (res.status === "approved") {
            setPairing(null);
            setError(null);
            setDone(true);
            refreshUser();
          } else if (res.status === "denied" || res.status === "expired") {
            setPairing(null);
            setError({ reason: res.status });
          }
        } catch (e) {
          if (!live) return;
          const message = String(e);
          if (message === noPairing || message === noKey) setPairing(null);
          setError(message);
        } finally {
          polling = false;
        }
      },
      Math.max(2, pairing.interval) * 1000,
    );
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [pairing, refreshUser]);

  return (
    <Dialog title={t("kit.pair.title", "Sign in to the Hub")} onClose={onClose}>
      <div className="space-y-4 break-words">
        <p className="text-sm text-text-secondary">
          {t("kit.pair.help", "Public multiplayer games, ratings and comments need a hub account. Your browser opens at mjolnircore.com/link — approve the code below there, signed in with Discord.")}
        </p>

        {error && <div role="alert"><ErrorNote>{error}</ErrorNote></div>}

        {done ? (
          <p role="status" className="text-sm text-accent-green">{t("kit.pair.linked", "Linked. Welcome back.")}</p>
        ) : pairing ? (
          <>
            <div className="rounded-lg border border-mjolnir-gold/40 bg-mjolnir-gold/5 py-4 text-center">
              <p className="text-xs uppercase tracking-wide text-text-secondary mb-1">{t("kit.pair.code", "Your code")}</p>
              <p className="text-3xl font-mono tracking-[0.3em] text-mjolnir-gold select-text">
                {pairing.user_code}
              </p>
            </div>
            <p role="status" className="flex items-center gap-2 text-xs text-text-secondary">
              <Spinner className="w-3 h-3" />
              {t("kit.pair.wait", "Waiting for approval…")}
            </p>
          </>
        ) : !error && (
          <p role="status" className="flex items-center gap-2 text-sm text-text-secondary">
            <Spinner />
            {t("kit.pair.request", "Asking the hub for a code…")}
          </p>
        )}

        {!done && (
          <div className="flex flex-wrap gap-2">
            {pairing ? (
              <ActionButton
                tone="neutral"
                size="sm"
                onClick={() => void openUrl(pairing.verification_url).catch((e) => setError(String(e)))}
              >
                {t("kit.pair.reopen", "Open the page again")}
              </ActionButton>
            ) : error && (
              <ActionButton tone="neutral" size="sm" onClick={() => void start()}>
                {t("kit.retry", "Retry")}
              </ActionButton>
            )}
            <ActionButton tone="neutral" size="sm" onClick={onClose}>
              {t("kit.cancel", "Cancel")}
            </ActionButton>
          </div>
        )}

        <p className="text-[11px] text-text-secondary">
          {t("kit.pair.permissions", "The launcher receives a key limited to reading, rating, commenting, listing your multiplayer games, sharing your looks and editing your profile's bio and links — it cannot publish mods. Revoke it any time under Account → API keys on the website.")}
        </p>
      </div>
    </Dialog>
  );
}
