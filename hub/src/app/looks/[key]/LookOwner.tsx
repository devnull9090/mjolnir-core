"use client";

import { useState } from "react";
import { useRouter } from "next/navigation";
import { ActionButton, ErrorNote, type LookSummary, type LookVisibility } from "@mjolnir/hub-kit";

import { Select, useHub } from "../../components/HubKit";
import { dropIccProfile } from "@/lib/image-size";

const VISIBILITY: { value: LookVisibility; label: string }[] = [
  { value: "public", label: "Public: listed on the looks page" },
  { value: "unlisted", label: "Unlisted: anyone with the link or code" },
  { value: "private", label: "Private: only you" },
];

const FIELD =
  "w-full rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground focus:border-gold/60";

/** `source` cropped to fill 16:9 at `width`, as a JPEG. Drawing it again also drops its metadata. */
async function render(source: ImageBitmap, width: number): Promise<Blob> {
  const height = (width * 9) / 16;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const scale = Math.max(width / source.width, height / source.height);
  const w = source.width * scale;
  const h = source.height * scale;
  const pen = canvas.getContext("2d")!;
  pen.imageSmoothingQuality = "high";
  pen.drawImage(source, (width - w) / 2, (height - h) / 2, w, h);
  const jpeg = await new Promise<Blob | null>((done) => canvas.toBlob(done, "image/jpeg", 0.9));
  if (!jpeg) throw new Error("That picture could not be read.");
  return new Blob([dropIccProfile(new Uint8Array(await jpeg.arrayBuffer()))], { type: "image/jpeg" });
}

/** What the owner can change here. The pieces change in game, where they can be tried on. */
export function LookOwner({ look }: { look: LookSummary }) {
  const { client } = useHub();
  const router = useRouter();
  const [name, setName] = useState(look.name);
  const [description, setDescription] = useState(look.description ?? "");
  const [visibility, setVisibility] = useState<LookVisibility>(look.visibility);
  const [busy, setBusy] = useState(false);
  const [asked, setAsked] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const run = async (what: () => Promise<void>, done: string) => {
    setBusy(true);
    setError(null);
    setNote(null);
    try {
      await what();
      setNote(done);
      router.refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const save = () =>
    run(async () => {
      await client.updateLook(look.id, { name: name.trim(), description: description.trim() || null, visibility });
    }, "Saved.");

  const upload = (file: File) =>
    run(async () => {
      const source = await createImageBitmap(file);
      await client.uploadLookImage(look.id, "full", await render(source, 1920));
      await client.uploadLookImage(look.id, "thumb", await render(source, 640));
    }, "Picture sent.");

  const remove = () =>
    run(async () => {
      await client.deleteLook(look.id);
      router.push("/looks");
    }, "Deleted.");

  return (
    <section aria-labelledby="yours" className="mt-12 max-w-2xl border-t border-border pt-8">
      <h2 id="yours" className="text-xl font-bold text-foreground">
        Your look
      </h2>
      <form
        className="mt-4 space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <label className="block space-y-1.5 text-sm text-text-muted">
          <span>Name</span>
          <input value={name} onChange={(e) => setName(e.target.value)} maxLength={60} required className={FIELD} />
        </label>
        <label className="block space-y-1.5 text-sm text-text-muted">
          <span>Description</span>
          <textarea
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            maxLength={500}
            rows={3}
            className={FIELD}
          />
        </label>
        <div className="space-y-1.5 text-sm text-text-muted">
          <span>Who can see it</span>
          <Select value={visibility} onChange={setVisibility} options={VISIBILITY} ariaLabel="Who can see it" className="w-full" />
        </div>
        <button
          type="submit"
          disabled={busy || !name.trim()}
          className="inline-flex min-h-10 cursor-pointer items-center rounded-lg bg-gold px-4 text-sm font-semibold text-background transition-all hover:brightness-110 disabled:opacity-60"
        >
          Save changes
        </button>
      </form>

      <div className="mt-8 space-y-1.5 text-sm text-text-muted">
        <label htmlFor="look-picture" className="block">
          Replace the picture (cropped to 16:9; it goes back to a moderator)
        </label>
        <input
          id="look-picture"
          type="file"
          accept="image/png,image/jpeg,image/webp"
          disabled={busy}
          onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = "";
            if (file) void upload(file);
          }}
          className="block w-full cursor-pointer text-sm file:mr-3 file:min-h-10 file:cursor-pointer file:rounded-lg file:border file:border-solid file:border-border-bright file:bg-surface file:px-4 file:font-semibold file:text-foreground"
        />
      </div>

      <div className="mt-8 flex flex-wrap items-center gap-3">
        {asked ? (
          <>
            <span className="text-sm text-text-muted">Delete this look and its picture for good?</span>
            <ActionButton tone="danger" size="sm" onClick={() => void remove()} disabled={busy}>
              Delete
            </ActionButton>
            <ActionButton tone="neutral" size="sm" onClick={() => setAsked(false)}>
              Keep it
            </ActionButton>
          </>
        ) : (
          <ActionButton tone="danger" size="sm" onClick={() => setAsked(true)}>
            Delete this look
          </ActionButton>
        )}
      </div>

      <div aria-live="polite" className="mt-4">
        {note && <p className="text-sm text-accent-green">{note}</p>}
        {error && <ErrorNote>{error}</ErrorNote>}
      </div>
    </section>
  );
}
