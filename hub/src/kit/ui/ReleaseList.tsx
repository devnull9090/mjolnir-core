/**
 * A mod's published releases, newest first.
 *
 * Every row shows what a client needs to decide whether to trust the bytes:
 * version, channel, size, and the SHA-256 the hub recorded at scan time. The
 * action per row differs by host — a download link on the website, an
 * install-this-version button in the launcher — so it arrives as a render
 * prop.
 */
import { useHubText } from "./context";
import type { ReactNode } from "react";

import type { Release } from "../types";
import { shortHash } from "./format";
import { Badge, Explain } from "./primitives";

export function ReleaseList({
  releases,
  action,
  emptyText,
  highlight,
}: {
  releases: Release[];
  action?: (release: Release) => ReactNode;
  emptyText?: string;
  /** Version to mark as the one currently installed. */
  highlight?: string | null;
}) {
  const { formatBytes, plural, t, timeAgo } = useHubText();
  if (releases.length === 0) {
    return <p className="text-sm text-[var(--mj-text-dim)]">{emptyText ?? t("kit.release.empty", "None published.")}</p>;
  }

  return (
    <div className="space-y-2">
      {releases.map((r) => (
        <div key={r.id} className="rounded-lg border border-[var(--mj-border)] p-3">
          <div className="flex items-center justify-between gap-2 mb-1">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1 min-w-0">
              <span className="font-mono text-sm text-[var(--mj-text)]">v{r.version}</span>
              {r.channel !== "stable" && <Badge tone="amber">{r.channel}</Badge>}
              {highlight === r.version && <Badge tone="green">{t("kit.release.installed", "installed")}</Badge>}
              {r.signature && (
                <Explain tip={t("kit.release.signature", "Carries an Ed25519 signature over its hash.")}>
                  <Badge tone="blue">{t("kit.release.signed", "signed")}</Badge>
                </Explain>
              )}
              {r.signer_fingerprint &&
                (r.signer_key_revoked ? (
                  <Explain tip={t("kit.release.revoked_title", "Author-signed, but the signing key has since been revoked.")}>
                    <Badge tone="amber">{t("kit.release.revoked", "key revoked")}</Badge>
                  </Explain>
                ) : (
                  <Explain
                    tip={t("kit.release.author_title", "Author-signed: the archive contents verified against key {key}… at publish.", { key: r.signer_fingerprint.slice(0, 16) })}
                  >
                    <Badge tone="green">{t("kit.release.author", "author-signed")}</Badge>
                  </Explain>
                ))}
            </div>
            {action?.(r)}
          </div>
          <div className="text-[11px] text-[var(--mj-text-dim)]">
            {timeAgo(r.created_at)} · {formatBytes(r.file_size)} · {plural("kit.release.downloads", r.download_count, "{count} download", "{count} downloads")}
            {r.published_by_username && <> · {t("kit.release.publisher", "published by {name}", { name: r.published_by_username })}</>}
          </div>
          {r.sha256 && (
            <div className="mt-1 font-mono text-[10px] text-[var(--mj-text-dim)]">
              <Explain tip={`sha256: ${r.sha256}`} className="[@media(pointer:coarse)]:min-h-8">
                sha256 {shortHash(r.sha256)}
              </Explain>
            </div>
          )}
          {r.changelog_md && (
            <p className="mt-2 text-xs text-[var(--mj-text-muted)] whitespace-pre-wrap break-words line-clamp-6">
              {r.changelog_md}
            </p>
          )}
        </div>
      ))}
    </div>
  );
}
