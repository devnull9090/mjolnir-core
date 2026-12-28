import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getLocale, modeName, rich, t } from "../i18n";
import { CheckCircle2, CloudUpload } from "lucide-react";
import { ErrorNote, Spinner, useHub } from "@mjolnir/hub-kit";
import Dialog from "./Dialog";
import { replayMessage } from "../launch/ReplayPlayer";
import { BookmarkList, formatDuration, formatMib, type ReplayBookmark } from "./ReplayModal";

interface Preview {
  film_name: string;
  raw_bytes: number;
  compressed_bytes: number;
  ticket: number;
  duration_ms: number;
  map_code: string;
  game_type: string;
  bookmarks: ReplayBookmark[];
}

interface Published {
  url: string;
  marker_saved: boolean;
}

function uploadMessage(message: string) {
  const rejected = /^The Hub did not accept the recording \(HTTP (\d+)\)\.$/.exec(message);
  if (rejected) return t("play.share.error.http", "The Hub did not accept the recording (HTTP {status}).", { status: rejected[1] });
  switch (message) {
    case "This recording is already on the Hub. Refresh Theater.":
      return t("play.share.error.exists", "This recording is already on the Hub. Refresh Theater.");
    case "The compressed film exceeds 24 MiB. You can still watch it locally.":
      return t("play.share.error.compressed", "The compressed film exceeds 24 MiB. You can still watch it locally.");
    case "Recording changed while reading. Refresh Theater and try again.":
      return t("play.share.error.changed", "Recording changed while reading. Refresh Theater and try again.");
    case "The recording changed after review. Please refresh Theater.":
      return t("play.share.error.review_changed", "The recording changed after review. Please refresh Theater.");
    case "Invalid Hub upload destination or size limit.":
      return t("play.share.error.invalid", "Invalid Hub upload destination or size limit.");
    case "The Hub’s receipt did not match the recording.":
      return t("play.share.error.mismatch", "The Hub’s receipt did not match the recording.");
    case "Missing Hub upload destination.":
      return t("play.share.error.destination", "Missing Hub upload destination.");
    case "Missing film name.":
      return t("play.share.error.name", "Missing film name.");
    case "Another recording was selected.":
      return t("play.share.error.other", "Another recording was selected.");
    case "Review this recording again before sharing.":
      return t("play.share.error.again", "Review this recording again before sharing.");
    case "Sign in again to share this recording.":
      return t("play.share.error.signin", "Sign in again to share this recording.");
    case "Sign in to the Hub again to share recordings.":
      return t("play.share.error.account", "Sign in to the Hub again to share recordings.");
    case "Another account has already shared this recording.":
      return t("play.share.error.duplicate", "Another account has already shared this recording.");
    case "The film is larger than the Hub allows.":
      return t("play.share.error.large", "The film is larger than the Hub allows.");
    case "Too many uploads. Wait a few minutes before trying again.":
      return t("play.share.error.busy", "Too many uploads. Wait a few minutes before trying again.");
    default: return replayMessage(message);
  }
}

function discard(ticket: number) {
  void invoke("discard_replay_upload", { ticket }).catch(console.error);
}

/** The review prepares a local snapshot. Only the final button can publish
 * the exact bytes that were reviewed, under the displayed account. */
export default function ShareFilm({ name, profile, onShared, onClose }: {
  name: string;
  profile: string | null;
  onShared: () => void;
  onClose: () => void;
}) {
  const { user, openUrl } = useHub();
  const [preview, setPreview] = useState<Preview | null>(null);
  const [include, setInclude] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [published, setPublished] = useState<Published | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let cancelled = false;
    let snapshot: Preview | undefined;
    // Also avoids preparing a large recording twice under StrictMode.
    const begin = window.setTimeout(() => {
      invoke<Preview>("prepare_replay_upload", { filmName: name, profile }).then((film) => {
        if (cancelled) discard(film.ticket);
        else {
          snapshot = film;
          setPreview(film);
        }
      }, (reason) => { if (!cancelled) setError(String(reason)); });
    }, 0);
    return () => {
      cancelled = true;
      clearTimeout(begin);
      if (snapshot) discard(snapshot.ticket);
    };
  }, [name, profile, attempt]);

  const share = async () => {
    if (!user || !preview || uploading) return;
    setUploading(true);
    try {
      const result = await invoke<Published>("upload_local_replay", {
        ticket: preview.ticket, account: user.id, includeBookmarks: include,
      });
      setPublished(result);
      onShared();
    } catch (e) {
      setError(String(e));
      setPreview(null);
    } finally {
      setUploading(false);
    }
  };

  return (
    <Dialog title={published ? t("play.share.shared", "Recording shared") : t("play.film.upload", "Upload to Hub")} busy={uploading} onClose={onClose}>
      {published ? (
        <div className="space-y-4 text-sm">
          <p className="flex items-center gap-2"><CheckCircle2 className="text-accent-green" size={18} /> {t("play.share.published", "Your recording is on the Hub.")}</p>
          <p className="select-text break-all text-xs text-text-secondary">{published.url}</p>
          {!published.marker_saved && <p className="text-mjolnir-gold">{t("play.share.marker", "The local sharing status could not be saved. Keep this link.")}</p>}
          <div className="flex justify-end gap-2">
            <button className="subtle-button" onClick={onClose}>{t("play.done", "Done")}</button>
            <button className="gold-button" onClick={() => openUrl(published.url)}>{t("play.film.view_hub", "View on Hub")}</button>
          </div>
        </div>
      ) : error ? (
        <div className="space-y-4">
          <ErrorNote>{uploadMessage(error)}</ErrorNote>
          <div className="flex justify-end gap-2">
            <button className="subtle-button" onClick={onClose}>{t("play.close", "Close")}</button>
            <button className="subtle-button" onClick={() => { setError(""); setAttempt((n) => n + 1); }}>{t("play.share.again", "Review again")}</button>
          </div>
        </div>
      ) : preview ? (
        <div className="space-y-4 text-[13px] leading-relaxed text-text-secondary">
          <div className="space-y-1 rounded-lg border border-border-subtle bg-surface-primary p-3">
            <p className="break-all font-medium text-text-primary">{preview.film_name}</p>
            {profile && <p className="break-all">{t("play.share.folder", "Local save folder · {profile}", { profile })}</p>}
            <p className={getLocale() === "en" ? "capitalize" : undefined}>
              {preview.map_code} · {preview.game_type === "unknown" ? t("play.share.unknown", "unknown") : modeName(preview.game_type)} · {formatDuration(preview.duration_ms)}
            </p>
            <p>{t("play.share.size", "{size} compressed of 24 MiB allowed", { size: formatMib(preview.compressed_bytes) })}</p>
          </div>
          <p>
            {rich("play.share.consent", "Publishing as {user} makes this recording public on the Hub for up to 90 days.", {
              user: <strong className="text-text-primary">{user?.display_name ?? user?.username}</strong>,
            })}{" "}
            {t("play.share.scrub", "The launcher removes the recorder’s computer and login details from the shared copy.")}{" "}
            {t("play.share.privacy", "Anyone can download it, including player names, game and account IDs and activity from private matches.")}
          </p>
          {preview.bookmarks.length > 0 && (
            <div>
              <label className="flex items-center gap-2 text-text-primary">
                <input type="checkbox" className="accent-mjolnir-gold" checked={include} disabled={uploading}
                  onChange={(e) => setInclude(e.target.checked)} />
                {t("play.share.include", "Include bookmarks ({count})", { count: preview.bookmarks.length })}
              </label>
              <details className="mt-2">
                <summary className="cursor-pointer">{t("play.share.review", "Review bookmark labels")}</summary>
                <BookmarkList items={preview.bookmarks} />
              </details>
            </div>
          )}
          <div className="flex justify-end gap-2">
            <button className="subtle-button" disabled={uploading} onClick={onClose}>{t("play.cancel", "Cancel")}</button>
            <button className="gold-button" onClick={() => void share()} disabled={!user || uploading}>
              {uploading ? <Spinner className="h-4 w-4" /> : <CloudUpload size={16} />}
              {uploading ? t("play.share.uploading", "Uploading…") : t("play.share.publish", "Publish recording")}
            </button>
          </div>
        </div>
      ) : (
        <div className="flex items-center gap-3 text-sm text-text-secondary" role="status">
          <Spinner className="h-4 w-4" /> {t("play.share.compress", "Checking and compressing locally…")}
        </div>
      )}
    </Dialog>
  );
}
