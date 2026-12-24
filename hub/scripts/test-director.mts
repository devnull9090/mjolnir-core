// The shot viewer, downloadable edit sheets and linked guides must agree even
// on a clean checkout with no game installation or original production files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { cameraCommands, films } from "../src/app/director/films";
import { getGuide } from "../src/lib/docs";

const base = new URL("../public/director/", import.meta.url);

test("Director keeps the two Grass Detail anchors and the standalone Overlook study", () => {
  assert.deepEqual(films.map(({ id, frames }) => [id, frames]), [
    ["part-1", 894], ["part-2", 894], ["overlook", 392],
  ]);
  assert.ok(films.every(({ youtube }) => youtube));
  assert.equal(films[2].inspiration?.creator, "@gamingnostaIgia");
});

for (const film of films) {
  test(`${film.title} has a guide, matching cameras and a complete edit`, () => {
    const guide = getGuide(film.guide.slice("/docs/guides/".length));
    assert.equal(guide?.section, "director");
    assert.ok(guide.body.includes(`/director#${film.id}`));
    if (film.youtube) {
      assert.ok(guide.body.includes(`[Watch in 4K](${film.youtube.wide})`));
      assert.ok(guide.body.includes(`[Watch the Short](${film.youtube.short})`));
    }
    if (film.inspiration) {
      const { creator, profile, clip } = film.inspiration;
      assert.ok(guide.body.includes(`[${creator}](${profile})`));
      assert.ok(guide.body.includes(`](${clip})`));
    }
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
      if (cells[3] === "End card") {
        assert.equal(first, 834);
        assert.equal(next, film.frames);
        assert.equal(duration, 60);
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
      if (film.id === "overlook") assert.ok(samples.has(mark.frame), `Missing frame ${mark.frame}`);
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
