// node --test tools/mcp/game/test_bridge_screen2.mjs
// Tests for the Screen-2 / zero-focus MCP game bridge upgrades:
//   - tool schema registration (game_window, game_menu, game_host, game_camera)
//   - in-process pipe framing for `window` and `capture` ops
//   - headless BMP -> PNG conversion (bmp_to_png.ps1) with zero desktop window access
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";
import { TOOLS, pipeCall } from "./game.mjs";

const execFileAsync = promisify(execFile);
const HERE = path.dirname(new URL(import.meta.url).pathname).replace(/^\/([A-Za-z]:)/, "$1");

let serial = 0;
function pipeAddress() {
  serial += 1;
  return process.platform === "win32"
    ? `\\\\.\\pipe\\mjolnir-screen2-test-${process.pid}-${serial}`
    : path.join(os.tmpdir(), `mjolnir-screen2-test-${process.pid}-${serial}.sock`);
}

function frame(headers, body) {
  const payload = Buffer.from(body, "utf8");
  const head = [
    "mjolnir-bridge 1",
    ...Object.entries(headers).map(([k, v]) => `${k} ${v}`),
    `bytes ${payload.length}`,
    "--",
    "",
  ].join("\n");
  return Buffer.concat([Buffer.from(head, "utf8"), payload]);
}

/** Write a minimal valid 24-bit uncompressed bottom-up BMP for testing bmp_to_png.ps1. */
function writeSolidBmp(filePath, width, height, bgr = [64, 160, 220]) {
  const stride = Math.ceil((width * 3) / 4) * 4;
  const imgSize = stride * height;
  const fileSize = 54 + imgSize;
  const buf = Buffer.alloc(fileSize);
  buf.write("BM", 0, "ascii");
  buf.writeUInt32LE(fileSize, 2);
  buf.writeUInt32LE(54, 10);
  buf.writeUInt32LE(40, 14);
  buf.writeInt32LE(width, 18);
  buf.writeInt32LE(height, 22);
  buf.writeUInt16LE(1, 26);
  buf.writeUInt16LE(24, 28);
  buf.writeUInt32LE(imgSize, 34);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const off = 54 + y * stride + x * 3;
      buf[off] = bgr[0];
      buf[off + 1] = bgr[1];
      buf[off + 2] = bgr[2];
    }
  }
  fs.writeFileSync(filePath, buf);
}

test("new Screen-2 and zero-focus tools are registered with expected schemas", () => {
  const byName = new Map(TOOLS.map((t) => [t.name, t]));
  for (const name of ["game_launch", "game_window", "game_menu", "game_host", "game_camera", "game_screenshot"]) {
    assert.ok(byName.has(name), `missing tool ${name}`);
  }
  assert.ok(byName.get("game_launch").inputSchema.properties.screen, "game_launch should accept screen");
  assert.ok(byName.get("game_screenshot").inputSchema.properties.no_focus, "game_screenshot should accept no_focus");
  assert.deepEqual(byName.get("game_host").inputSchema.required, ["map"]);
});

test("in-process window and capture ops round-trip over the bridge pipe", async () => {
  const addr = pipeAddress();
  const seenOps = [];
  const server = net.createServer((socket) => {
    let raw = "";
    socket.on("data", (chunk) => {
      raw += chunk.toString("utf8");
      const split = raw.indexOf("\n--\n");
      if (split < 0) return;
      const head = raw.slice(0, split);
      const body = raw.slice(split + 4);
      const op = head.match(/\nop ([^\n]+)/)?.[1];
      const id = Number(head.match(/\nid (\d+)/)?.[1]);
      seenOps.push({ op, body });
      if (op === "window") {
        const reply = JSON.stringify({
          ok: true,
          monitor: "\\\\.\\DISPLAY2",
          x: 5760,
          y: 300,
          clientWidth: 1906,
          clientHeight: 1072,
        });
        socket.end(frame({ id, ok: 1 }, reply));
      } else if (op === "capture") {
        const reply = JSON.stringify({
          ok: true,
          method: "PrintWindow",
          width: 1906,
          height: 1072,
          blank: false,
        });
        socket.end(frame({ id, ok: 1 }, reply));
      }
    });
  });
  await new Promise((resolve) => server.listen(addr, resolve));

  const winRes = await pipeCall(addr, frame({ id: 10, op: "window" }, "secondary right 1906 1072 300"), 10, 2000);
  assert.equal(winRes.ok, true);
  assert.equal(JSON.parse(winRes.body).monitor, "\\\\.\\DISPLAY2");

  const capRes = await pipeCall(addr, frame({ id: 11, op: "capture" }, "0 C:\\temp\\shot.bmp"), 11, 2000);
  assert.equal(capRes.ok, true);
  assert.equal(JSON.parse(capRes.body).method, "PrintWindow");

  assert.deepEqual(
    seenOps.map((s) => s.op),
    ["window", "capture"]
  );
  await new Promise((resolve) => server.close(resolve));
});

test("bmp_to_png.ps1 converts and downscales a 24-bit BMP without desktop window access", async (t) => {
  if (process.platform !== "win32") {
    t.skip("PowerShell System.Drawing test is Windows-only");
    return;
  }
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "mjolnir-bmp2png-"));
  const inBmp = path.join(tmp, "frame.bmp");
  const outPng = path.join(tmp, "frame.png");
  try {
    writeSolidBmp(inBmp, 320, 180);
    const { stdout } = await execFileAsync("powershell", [
      "-NoProfile",
      "-NonInteractive",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      path.join(HERE, "bmp_to_png.ps1"),
      "-InFile",
      inBmp,
      "-OutFile",
      outPng,
      "-MaxWidth",
      "160",
    ]);
    const parsed = JSON.parse(stdout.trim().split(/\r?\n/).pop());
    assert.equal(parsed.ok, true);
    assert.equal(parsed.width, 160);
    assert.equal(parsed.height, 90);
    assert.equal(parsed.source, "320 x 180");
    const bytes = fs.readFileSync(outPng);
    // PNG magic signature
    assert.deepEqual([...bytes.subarray(0, 8)], [137, 80, 78, 71, 13, 10, 26, 10]);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
