import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { CheckCircle2, CloudUpload } from "lucide-react";
import { ErrorNote, Spinner, useHub } from "@mjolnir/hub-kit";
import Dialog from "./Dialog";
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
    <Dialog title={published ? "Recording shared" : "Upload to Hub"} busy={uploading} onClose={onClose}>
      {published ? (
        <div className="space-y-4 text-sm">
          <p className="flex items-center gap-2"><CheckCircle2 className="text-accent-green" size={18} /> Your recording is on the Hub.</p>
          <p className="select-text break-all text-xs text-text-secondary">{published.url}</p>
          {!published.marker_saved && <p className="text-mjolnir-gold">The local sharing status could not be saved. Keep this link.</p>}
          <div className="flex justify-end gap-2">
            <button className="subtle-button" onClick={onClose}>Done</button>
            <button className="gold-button" onClick={() => openUrl(published.url)}>View on Hub</button>
          </div>
        </div>
      ) : error ? (
        <div className="space-y-4">
          <ErrorNote>{error}</ErrorNote>
          <div className="flex justify-end gap-2">
            <button className="subtle-button" onClick={onClose}>Close</button>
            <button className="subtle-button" onClick={() => { setError(""); setAttempt((n) => n + 1); }}>Review again</button>
          </div>
        </div>
      ) : preview ? (
        <div className="space-y-4 text-[13px] leading-relaxed text-text-secondary">
          <div className="space-y-1 rounded-lg border border-border-subtle bg-surface-primary p-3">
            <p className="break-all font-medium text-text-primary">{preview.film_name}</p>
            {profile && <p className="break-all">Local save folder · {profile}</p>}
            <p className="capitalize">{preview.map_code} · {preview.game_type} · {formatDuration(preview.duration_ms)}</p>
            <p>{formatMib(preview.compressed_bytes)} compressed of 24 MiB allowed</p>
          </div>
          <p>
            Publishing as <strong className="text-text-primary">{user?.display_name ?? user?.username}</strong> makes this recording public on the Hub for up to 90 days.
            The launcher removes the recorder’s computer and login details from the shared copy.
            Anyone can download it, including player names, game and account IDs and activity from private matches.
          </p>
          {preview.bookmarks.length > 0 && (
            <div>
              <label className="flex items-center gap-2 text-text-primary">
                <input type="checkbox" className="accent-mjolnir-gold" checked={include} disabled={uploading}
                  onChange={(e) => setInclude(e.target.checked)} />
                Include bookmarks ({preview.bookmarks.length})
              </label>
              <details className="mt-2">
                <summary className="cursor-pointer">Review bookmark labels</summary>
                <BookmarkList items={preview.bookmarks} />
              </details>
            </div>
          )}
          <div className="flex justify-end gap-2">
            <button className="subtle-button" disabled={uploading} onClick={onClose}>Cancel</button>
            <button className="gold-button" onClick={() => void share()} disabled={!user || uploading}>
              {uploading ? <Spinner className="h-4 w-4" /> : <CloudUpload size={16} />}
              {uploading ? "Uploading…" : "Publish recording"}
            </button>
          </div>
        </div>
      ) : (
        <div className="flex items-center gap-3 text-sm text-text-secondary" role="status">
          <Spinner className="h-4 w-4" /> Checking and compressing locally…
        </div>
      )}
    </Dialog>
  );
}
