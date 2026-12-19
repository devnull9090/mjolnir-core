import { MAX_ARCHIVE_BYTES, MAX_MULTIPART_ARCHIVE_BYTES } from "./archive-limits";

type Part = { part: number; etag: string };
type Upload = {
  upload_id: string;
  min_part_bytes: number;
  max_part_bytes: number;
  max_archive_bytes: number;
};

/** Upload to an existing draft. Both paths finish with the same scan and review. */
export async function uploadReleaseArchive(
  releaseId: string,
  file: Blob,
  report: (message: string) => void,
  request: typeof fetch = fetch,
) {
  if (!file.size) throw new Error("Choose a nonempty archive.");
  if (file.size > MAX_MULTIPART_ARCHIVE_BYTES) throw new Error("The archive exceeds 1 GiB.");

  const base = `/api/v1/releases/${encodeURIComponent(releaseId)}`;
  async function send(path: string, init: RequestInit) {
    const response = await request(base + path, init);
    if (!response.ok) {
      const error = await response.json().catch(() => null);
      throw new Error(error?.message ?? error?.error ?? `Release request failed (HTTP ${response.status}).`);
    }
    return response;
  }

  if (file.size <= MAX_ARCHIVE_BYTES) {
    report("Uploading archive…");
    await send("/archive", { method: "PUT", headers: { "Content-Type": "application/zip" }, body: file });
  } else {
    report("Starting upload…");
    const start = await send("/archive/multipart", { method: "POST" });
    const upload: Upload = await start.json();
    if (!upload.upload_id || !(upload.min_part_bytes > 0 && upload.max_part_bytes >= upload.min_part_bytes)) {
      throw new Error("The Hub did not return a valid upload session.");
    }
    const path = `/archive/multipart/${encodeURIComponent(upload.upload_id)}`;
    try {
      if (file.size > upload.max_archive_bytes) throw new Error("Archive exceeds the Hub upload limit.");
      // Equal-sized parts except the tail. 32 MiB also keeps a 1 GiB release
      // within the publisher's request budget without buffering the full file.
      const size = Math.min(upload.max_part_bytes, Math.max(upload.min_part_bytes, 32 * 1024 * 1024));
      const count = Math.ceil(file.size / size);
      const parts: Part[] = [];
      for (let i = 0; i < count; i++) {
        report(`Uploading part ${i + 1} of ${count}…`);
        const result = await send(`${path}/${i + 1}`, {
          method: "PUT",
          headers: { "Content-Type": "application/octet-stream" },
          body: file.slice(i * size, (i + 1) * size),
        });
        const part: Part = await result.json();
        if (part.part !== i + 1 || !part.etag) throw new Error("Could not verify the uploaded part.");
        parts.push(part);
      }
      report("Assembling archive…");
      const joined = await send(`${path}/complete`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ parts }),
      });
      if ((await joined.json()).file_size !== file.size) throw new Error("Uploaded archive size differs.");
    } catch (error) {
      // Only abandon this attempt. Never remove a release or discard a scan.
      await request(base + path, { method: "DELETE" }).catch(() => {});
      throw error;
    }
  }
  report("Scanning archive…");
  await send("/complete", { method: "POST" });
}
