import assert from "node:assert/strict";
import { test } from "node:test";
import { MAX_ARCHIVE_BYTES, MAX_MULTIPART_ARCHIVE_BYTES } from "../src/lib/archive-limits";
import { uploadReleaseArchive } from "../src/lib/release-upload";

const mib = 1024 * 1024;
const base = "/api/v1/releases/draft";
const multi = base + "/archive/multipart";
const session = multi + "/upload%2F1";
const bytes = 92 * mib + 3;

// Only the part boundaries matter here. Avoid allocating a full map archive.
function archive(size: number) {
  return {
    size,
    slice(start: number, end: number) {
      return { start, size: Math.min(end, size) - start };
    },
  } as unknown as Blob;
}

function server(failure = "") {
  const calls: string[] = [];
  const progress: string[] = [];
  const request: typeof fetch = async (url, init) => {
    calls.push(`${init?.method} ${url}`);
    if (url === multi) {
      return Response.json({
        upload_id: "upload/1", min_part_bytes: 5 * mib, max_part_bytes: 32 * mib,
        max_archive_bytes: MAX_MULTIPART_ARCHIVE_BYTES,
      });
    }
    if (url === session && init?.method === "DELETE") return new Response(null, { status: 204 });
    if (url === session + "/complete") {
      assert.deepEqual(JSON.parse(String(init?.body)), {
        parts: [1, 2, 3].map((part) => ({ part, etag: "tag" + part })),
      });
      return Response.json({ file_size: failure === "size" ? bytes - 1 : bytes });
    }
    if (url === base + "/archive") {
      assert.equal((init?.body as Blob).size, MAX_ARCHIVE_BYTES);
      return Response.json({});
    }
    if (url === base + "/complete") {
      if (failure === "scan") return Response.json({ message: "Scan failed" }, { status: 409 });
      return Response.json({ status: "published" });
    }
    const part = Number(String(url).split("/").pop());
    assert.equal(url, session + "/" + part);
    const start = (part - 1) * 32 * mib;
    assert.deepEqual(init?.body, { start, size: Math.min(32 * mib, bytes - start) });
    if (failure === "part" && part === 2) throw new Error("Disconnected");
    return Response.json({ part, etag: "tag" + part });
  };
  const upload = (size = bytes) =>
    uploadReleaseArchive("draft", archive(size), (message) => progress.push(message), request);
  return { calls, progress, upload };
}

test("the direct upload limit is inclusive and the archive is scanned once", async () => {
  const { calls, upload } = server();
  await upload(MAX_ARCHIVE_BYTES);
  assert.deepEqual(calls, [`PUT ${base}/archive`, `POST ${base}/complete`]);
});

test("large releases send ordered parts, then assemble and scan", async () => {
  const { calls, progress, upload } = server();
  await upload();
  assert.deepEqual(calls, [
    `POST ${multi}`, `PUT ${session}/1`, `PUT ${session}/2`, `PUT ${session}/3`,
    `POST ${session}/complete`, `POST ${base}/complete`,
  ]);
  assert.match(progress.at(-1)!, /Scanning/);
});

test("empty or oversized archives never open an upload", async () => {
  const { calls, upload } = server();
  await assert.rejects(upload(0), /nonempty/);
  await assert.rejects(upload(MAX_MULTIPART_ARCHIVE_BYTES + 1), /1 GiB/);
  assert.deepEqual(calls, []);
});

test("a failed part abandons only this upload and never asks for a scan", async () => {
  const { calls, upload } = server("part");
  await assert.rejects(upload(), /Disconnected/);
  assert.deepEqual(calls, [`POST ${multi}`, `PUT ${session}/1`, `PUT ${session}/2`, `DELETE ${session}`]);
});

test("a size mismatch prevents publication", async () => {
  const { calls, upload } = server("size");
  await assert.rejects(upload(), /size differs/);
  assert.ok(!calls.includes(`POST ${base}/complete`));
});

test("the owner sees scan failures after assembly", async () => {
  const { calls, upload } = server("scan");
  await assert.rejects(upload(), /Scan failed/);
  assert.equal(calls.at(-1), `POST ${base}/complete`);
});
