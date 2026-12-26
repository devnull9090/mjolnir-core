"use client";

/**
 * Self-service API keys: create with scopes, see the key exactly once,
 * revoke. The listing shows prefixes only — the server stores hashes.
 */
import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { Copy, Fingerprint, KeyRound, Plus, Trash2 } from "lucide-react";

import { PageShell } from "../../components/ui";

const ALL_SCOPES = ["mods:read", "mods:write", "ratings:write", "comments:write", "looks:write", "profile:write"];

interface Key {
  id: string;
  name: string;
  key_prefix: string;
  scopes: string[];
  last_used_at: string | null;
  expires_at: string | null;
  created_at: string;
}

interface SigningKey {
  id: string;
  fingerprint: string;
  label: string;
  created_at: string;
  last_used_at: string | null;
}

export default function ApiKeysPage() {
  const [signedIn, setSignedIn] = useState<boolean | null>(null);
  const [keys, setKeys] = useState<Key[]>([]);
  const [name, setName] = useState("");
  const [scopes, setScopes] = useState<string[]>(["mods:read"]);
  const [fresh, setFresh] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const [signingKeys, setSigningKeys] = useState<SigningKey[]>([]);

  const load = useCallback(
    () =>
      Promise.all([
        fetch("/api/v1/account/api-keys")
          .then((r) => {
            setSignedIn(r.ok);
            return r.ok ? r.json() : { keys: [] };
          })
          .then((d) => setKeys(d.keys)),
        fetch("/api/v1/account/signing-keys")
          .then((r) => (r.ok ? r.json() : { keys: [] }))
          .then((d) => setSigningKeys(d.keys)),
      ]),
    [],
  );

  const revokeSigningKey = async (id: string) => {
    if (!window.confirm("Revoke this signing key? Uploads signed with it will be rejected.")) return;
    await fetch(`/api/v1/account/signing-keys/${id}`, { method: "DELETE" });
    await load();
  };

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    setBusy(true);
    setError(null);
    const res = await fetch("/api/v1/account/api-keys", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name, scopes }),
    });
    const body = await res.json().catch(() => ({}));
    if (res.ok) {
      setFresh(body.key);
      setName("");
      await load();
    } else {
      setError(body.message ?? body.error ?? "Failed");
    }
    setBusy(false);
  };

  const revoke = async (id: string) => {
    if (!window.confirm("Revoke this API key? Anything still using it stops working.")) return;
    await fetch(`/api/v1/account/api-keys/${id}`, { method: "DELETE" });
    await load();
  };

  return (
    <PageShell width="2xl">
        <h1 className="flex items-center gap-3 text-3xl font-black text-foreground mb-2">
          <KeyRound className="w-7 h-7 text-gold" />
          API keys
        </h1>
        <p className="text-text-muted text-sm mb-8">
          For mod managers and other tools integrating with{" "}
          <Link href="/docs/api" className="text-gold hover:underline">
            the open API
          </Link>
          . Keys are scoped, revocable, and shown exactly once.
        </p>

        {signedIn === false && (
          <div className="rounded-xl border border-border p-8 text-center">
            <p className="text-text-muted mb-4">Sign in to manage keys.</p>
            {/* eslint-disable-next-line @next/next/no-html-link-for-pages */}
            <a
              href="/api/v1/auth/discord?next=/account/keys"
              className="inline-block px-4 py-2 text-sm font-semibold rounded-lg bg-[#5865F2] text-white hover:brightness-110"
            >
              Sign in with Discord
            </a>
          </div>
        )}

        {signedIn && (
          <>
            {/* Create */}
            <div className="rounded-xl border border-border p-5 mb-8">
              <div className="flex flex-col gap-2 mb-3 sm:flex-row">
                <input
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="Key name, e.g. my-mod-manager"
                  className="flex-1 min-w-0 px-3 py-2 text-sm rounded-lg bg-background border border-border text-foreground placeholder:text-text-dim focus:border-gold/60 focus:outline-none"
                />
                <button
                  onClick={create}
                  disabled={busy || !name.trim() || scopes.length === 0}
                  className="flex items-center justify-center gap-2 px-4 py-2 text-sm font-semibold rounded-lg bg-gold text-background disabled:opacity-40"
                >
                  <Plus className="w-4 h-4" />
                  Create
                </button>
              </div>
              <div className="flex flex-wrap gap-2">
                {ALL_SCOPES.map((s) => (
                  <label
                    key={s}
                    className={`inline-flex min-h-9 items-center px-3 py-1 rounded-lg border text-xs font-mono cursor-pointer transition-colors sm:[@media(pointer:fine)]:min-h-0 sm:px-2.5 ${
                      scopes.includes(s)
                        ? "border-gold/60 text-gold"
                        : "border-border text-text-dim hover:text-foreground"
                    }`}
                  >
                    <input
                      type="checkbox"
                      className="hidden"
                      checked={scopes.includes(s)}
                      onChange={(e) =>
                        setScopes((p) => (e.target.checked ? [...p, s] : p.filter((x) => x !== s)))
                      }
                    />
                    {s}
                  </label>
                ))}
              </div>
              {error && <p className="mt-3 text-sm text-red-400">{error}</p>}
            </div>

            {/* Fresh key, shown once */}
            {fresh && (
              <div className="mb-8 rounded-xl border border-gold/40 bg-gold/5 p-4">
                <p className="text-sm text-foreground font-semibold mb-2">
                  Copy this key now — it will not be shown again.
                </p>
                <div className="flex items-center gap-2">
                  <code className="flex-1 px-3 py-2 text-xs font-mono rounded-lg bg-background border border-border text-gold break-all">
                    {fresh}
                  </code>
                  <button
                    onClick={() => navigator.clipboard.writeText(fresh)}
                    className="p-2 rounded-lg border border-border text-text-muted hover:text-foreground"
                    aria-label="Copy key"
                  >
                    <Copy className="w-4 h-4" />
                  </button>
                </div>
              </div>
            )}

            {/* Listing */}
            <div className="space-y-2">
              {keys.map((k) => (
                <div key={k.id} className="flex items-center gap-3 rounded-lg border border-border px-4 py-3">
                  <div className="flex-1 min-w-0">
                    <div className="flex flex-wrap items-center gap-x-2">
                      <span className="min-w-0 break-words text-sm font-semibold text-foreground">{k.name}</span>
                      <code className="text-[11px] font-mono text-text-dim">{k.key_prefix}…</code>
                    </div>
                    <div className="text-[11px] text-text-dim mt-0.5">
                      {k.scopes.join(" · ")}
                      {k.last_used_at ? ` · last used ${k.last_used_at.slice(0, 10)}` : " · never used"}
                    </div>
                  </div>
                  <button
                    onClick={() => revoke(k.id)}
                    className="-m-2.5 shrink-0 p-2.5 text-text-dim hover:text-red-400"
                    aria-label={`Revoke ${k.name}`}
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              ))}
              {keys.length === 0 && <p className="text-sm text-text-dim">No keys yet.</p>}
            </div>

            {/* Signing keys — registered by the tag editor, one per device.
                Revoking one stops future uploads signed with it; releases it
                already signed keep their history. */}
            <h2 className="flex items-center gap-2 text-xl font-black text-foreground mt-12 mb-2">
              <Fingerprint className="w-5 h-5 text-gold" />
              Signing keys
            </h2>
            <p className="text-text-muted text-sm mb-4">
              Each device you publish from signs your releases with its own key, registered
              here automatically. Revoke anything you don&rsquo;t recognize — future uploads
              signed with it will be rejected.
            </p>
            <div className="space-y-2">
              {signingKeys.map((k) => (
                <div
                  key={k.id}
                  className="flex items-center gap-3 rounded-lg border border-border px-4 py-3"
                >
                  <div className="flex-1 min-w-0">
                    <div className="flex flex-wrap items-center gap-x-2">
                      <span className="min-w-0 break-words text-sm font-semibold text-foreground">{k.label}</span>
                      <code className="text-[11px] font-mono text-text-dim">
                        {k.fingerprint.slice(0, 16)}…
                      </code>
                    </div>
                    <div className="text-[11px] text-text-dim mt-0.5">
                      added {k.created_at.slice(0, 10)}
                      {k.last_used_at
                        ? ` · last signed ${k.last_used_at.slice(0, 10)}`
                        : " · never used"}
                    </div>
                  </div>
                  <button
                    onClick={() => revokeSigningKey(k.id)}
                    className="-m-2.5 shrink-0 p-2.5 text-text-dim hover:text-red-400"
                    aria-label={`Revoke ${k.label}`}
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              ))}
              {signingKeys.length === 0 && (
                <p className="text-sm text-text-dim">
                  None yet. Publishing from the MJOLNIR Tag Editor registers this device&rsquo;s
                  key automatically.
                </p>
              )}
            </div>
          </>
        )}
    </PageShell>
  );
}
