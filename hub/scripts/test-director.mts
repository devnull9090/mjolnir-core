// The shot viewer, downloadable edit sheets and linked guides must agree even
// on a clean checkout with no game installation or original production files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { cameraCommands, films, moveSet } from "../src/app/director/films";
import { getGuide } from "../src/lib/docs";

const base = new URL("../public/director/", import.meta.url);

test("Director keeps the original links and orders the holiday films from dinner to midnight", () => {
  assert.deepEqual(films.map(({ id, frames }) => [id, frames]), [
    ["part-1", 894], ["part-2", 894], ["overlook", 392],
    ["christmas", 1965], ["landing", 1800], ["chef", 900], ["everybody-in", 1800],
  ]);
  const videos = new Set<string>();
  for (const { youtube, tiktok } of films) {
    assert.ok(youtube && tiktok);
    assert.match(youtube.wide, /^https:\/\/www\.youtube\.com\/watch\?v=[\w-]{11}$/);
    assert.match(youtube.short, /^https:\/\/www\.youtube\.com\/shorts\/[\w-]{11}$/);
    assert.match(tiktok, /^https:\/\/www\.tiktok\.com\/@devnull9090\/video\/\d+$/);
    videos.add(youtube.wide.slice(-11)).add(youtube.short.slice(-11)).add(tiktok);
  }
  assert.equal(videos.size, films.length * 3);
  assert.equal(films[2].inspiration?.creator, "@gamingnostaIgia");
});

test("moving the galley preserves both camera angles and the original coordinates", () => {
  const film = films.find(({ id }) => id === "chef")!;
  const origin = film.stageOrigin!;
  assert.deepEqual(origin, [30200, 43900, 27700]);
  for (const mark of film.marks) {
    for (const pose of [mark.wide, mark.portrait]) {
      const original = [...pose];
      assert.deepEqual(moveSet(pose, origin, origin.map(String)), original);
      const moved = moveSet(pose, origin, ["-100", "40.5", "0"])!;
      assert.deepEqual(moved.slice(3), original.slice(3));
      assert.ok(Math.abs(moved[0] - original[0] + 30300) < 0.001);
      assert.ok(Math.abs(moved[1] - original[1] + 43859.5) < 0.001);
      assert.ok(Math.abs(moved[2] - original[2] + 27700) < 0.001);
      assert.deepEqual(pose, original);
      assert.equal(moveSet(pose, origin, ["1", "", "3"]), null);
      assert.equal(moveSet(pose, origin, ["1", "2", "NaN"]), null);
    }
  }
});

// The last row of some edits is a held title or black with no camera to copy.
const tails = new Map([
  ["part-1", 60], ["part-2", 60], ["christmas", 90], ["landing", 8], ["chef", 45],
]);

for (const film of films) {
  test(`${film.title} has a guide, matching cameras and a complete edit`, () => {
    const guide = getGuide(film.guide.slice("/docs/guides/".length));
    assert.equal(guide?.section, "director");
    assert.ok(guide.body.includes(`/director#${film.id}`));
    assert.ok(guide.body.includes(`/director/${film.sheet}`));
    if (film.tiktok) assert.ok(guide.body.includes(`[TikTok](${film.tiktok})`));
    if (film.youtube) {
      assert.ok(guide.body.includes(`[Watch in 4K](${film.youtube.wide})`));
      assert.ok(guide.body.includes(`[Watch the Short](${film.youtube.short})`));
    }
    if (film.inspiration) {
      const { creator, profile, clip } = film.inspiration;
      assert.ok(guide.body.includes(`[${creator}](${profile})`));
      assert.ok(guide.body.includes(`](${clip})`));
    }
    assert.equal(new Set(film.marks.map((m) => m.frame)).size, 6);
    assert.ok(film.marks.some((m) => m.frame === film.openingFrame));

    const rows = readFileSync(new URL(film.sheet, base), "utf8").trimEnd().split(/\r?\n/).slice(1);
    const samples = new Set<number>();
    let next = 0;
    for (const row of rows) {
      // Direction and sound are free text. Read numeric columns from either end.
      const cells = row.split(",");
      const [first, last, duration] = cells.slice(0, 3).map(Number);
      assert.equal(first, next);
      assert.ok(duration > 0 && last === first + duration - 1);
      next = last + 1;
      if (next === film.frames && tails.has(film.id)) {
        assert.equal(cells[3], film.id === "landing" ? "Black" : "End card");
        assert.equal(duration, tails.get(film.id));
        assert.ok(cells.slice(-15).every((v) => v === ""));
        continue;
      }
      const columns = cells.slice(-15);
      assert.ok(columns.every((value) => value.trim().length > 0));
      const [sample, ...poses] = columns.map(Number);
      assert.ok(sample >= first && sample <= last);
      samples.add(sample);
      assert.ok(poses.every(Number.isFinite));
      const mark = film.marks.find((m) => m.frame === sample);
      if (mark) assert.deepEqual(poses, [...mark.wide, ...mark.portrait]);
    }
    assert.equal(next, film.frames);

    for (const mark of film.marks) {
      assert.ok(mark.frame >= 0 && mark.frame < film.frames);
      // The Grass Detail sheets sample once per cut, sometimes covering several marks.
      if (film.id !== "part-1" && film.id !== "part-2") {
        assert.ok(samples.has(mark.frame), `Missing frame ${mark.frame}`);
      }
      for (const view of ["wide", "portrait"] as const) {
        const pose = mark[view];
        assert.ok(pose.every(Number.isFinite) && pose[6] >= 5 && pose[6] <= 170);
        const [x, y, z, pitch, yaw, roll, fov] = pose;
        assert.deepEqual(cameraCommands(pose), [
          `mjolnir_camera pos ${x} ${y} ${z}`,
          `mjolnir_camera rot ${pitch} ${yaw} ${roll}`,
          `mjolnir_camera fov ${fov}`,
        ]);
      }
    }
  });
}

test("the public Director folder contains only the referenced stills and sheets", () => {
  const assets = films.flatMap(({ id, sheet, marks }) => [
    sheet,
    ...marks.flatMap(({ frame }) => [
      `${id}-${frame}-wide.webp`,
      `${id}-${frame}-portrait.webp`,
    ]),
  ]);
  assert.deepEqual(readdirSync(base).sort(), assets.sort());
});
