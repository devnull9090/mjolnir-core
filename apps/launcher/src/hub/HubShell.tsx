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
import { hubClient } from "./client";

interface Pairing {
  user_code: string;
  verification_url: string;
  interval: number;
  expires_in: number;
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
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [open, setOpen] = useState(false);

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
      {open && (
        <PairingDialog
          pairing={pairing}
          setPairing={setPairing}
          onClose={() => {
            setOpen(false);
            setPairing(null);
          }}
        />
      )}
    </HubProvider>
  );
}

function PairingDialog({
  pairing,
  setPairing,
  onClose,
}: {
  pairing: Pairing | null;
  setPairing: (p: Pairing | null) => void;
  onClose: () => void;
}) {
  const { refreshUser } = useHub();
  const [failure, setError] = useState<string | { reason: "denied" | "expired" } | null>(null);
  const error = failure && typeof failure !== "string"
    ? failure.reason === "denied"
      ? t("kit.pair.denied", "The request was denied on the website.")
      : t("kit.pair.expired", "That code expired. Start again for a fresh one.")
    : failure;
  const [status, setStatus] = useState<"starting" | "waiting" | "done">("starting");
  const started = useRef(false);

  const start = useCallback(async () => {
    setError(null);
    setStatus("starting");
    try {
      const p = await invoke<Pairing>("hub_auth_start");
      setPairing(p);
      setStatus("waiting");
      await openUrl(p.verification_url);
    } catch (e) {
      setError(String(e));
      setStatus("starting");
    }
  }, [setPairing]);

  useEffect(() => {
    // React runs effects twice in development; one handshake is enough.
    if (started.current) return;
    started.current = true;
    void start();
  }, [start]);

  // Poll for the approval. The hub tells us how often it wants to be asked.
  useEffect(() => {
    if (status !== "waiting" || !pairing) return;
    let live = true;
    const timer = setInterval(
      async () => {
        try {
          const res = await invoke<{ status: string }>("hub_auth_poll");
          if (!live) return;
          if (res.status === "approved") {
            setStatus("done");
            refreshUser();
            setTimeout(onClose, 1200);
          } else if (res.status === "denied") {
            setError({ reason: "denied" });
            setStatus("starting");
          } else if (res.status === "expired") {
            setError({ reason: "expired" });
            setStatus("starting");
          }
        } catch (e) {
          if (live) setError(String(e));
        }
      },
      Math.max(2, pairing.interval) * 1000,
    );
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [status, pairing, refreshUser, onClose]);

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 flex items-center justify-center p-6"
      role="dialog"
      aria-modal="true"
      aria-label={t("kit.pair.dialog", "Sign in to the hub")}
      onClick={onClose}
    >
      <div
        className="w-full max-w-md max-h-full overflow-y-auto rounded-xl border border-border-subtle bg-surface-secondary p-6 space-y-4"
        onClick={(e) => e.stopPropagation()}
      >
        <div>
          <h2 className="text-lg font-bold">{t("kit.pair.title", "Sign in to the Hub")}</h2>
          <p className="text-sm text-text-secondary mt-1">
            {t("kit.pair.help", "Public multiplayer games, ratings and comments need a hub account. Your browser opens at mjolnircore.com/link — approve the code below there, signed in with Discord.")}
          </p>
        </div>

        {error && <ErrorNote>{error}</ErrorNote>}

        {status === "done" ? (
          <p className="text-sm text-accent-green">{t("kit.pair.linked", "Linked. Welcome back.")}</p>
        ) : pairing ? (
          <>
            <div className="rounded-lg border border-mjolnir-gold/40 bg-mjolnir-gold/5 py-4 text-center">
              <p className="text-xs uppercase tracking-wide text-text-secondary mb-1">{t("kit.pair.code", "Your code")}</p>
              <p className="text-3xl font-mono tracking-[0.3em] text-mjolnir-gold select-text">
                {pairing.user_code}
              </p>
            </div>
            <p className="flex items-center gap-2 text-xs text-text-secondary">
              <Spinner className="w-3 h-3" />
              {t("kit.pair.wait", "Waiting for approval…")}
            </p>
            <div className="flex flex-wrap gap-2">
              <ActionButton
                tone="neutral"
                size="sm"
                onClick={() => void openUrl(pairing.verification_url)}
              >
                {t("kit.pair.reopen", "Open the page again")}
              </ActionButton>
              <ActionButton tone="neutral" size="sm" onClick={onClose}>
                {t("kit.cancel", "Cancel")}
              </ActionButton>
            </div>
          </>
        ) : (
          <div className="flex items-center gap-2 text-sm text-text-secondary">
            <Spinner />
            {t("kit.pair.request", "Asking the hub for a code…")}
            <ActionButton tone="neutral" size="sm" onClick={() => void start()}>
              {t("kit.retry", "Retry")}
            </ActionButton>
          </div>
        )}

        <p className="text-[11px] text-text-secondary">
          {t("kit.pair.permissions", "The launcher receives a key limited to reading, rating, commenting, listing your multiplayer games, sharing your looks and editing your profile's bio and links — it cannot publish mods. Revoke it any time under Account → API keys on the website.")}
        </p>
      </div>
    </div>
  );
}
