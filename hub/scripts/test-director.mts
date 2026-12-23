// The shot viewer, downloadable edit sheets and linked guides must agree even
// on a clean checkout with no game installation or original production files.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { cameraCommands, films } from "../src/app/director/films";
import { getGuide } from "../src/lib/docs";

const base = new URL("../public/director/", import.meta.url);

for (const film of films) {
  test(`Grass Detail ${film.part} has a guide, matching cameras and a complete edit`, () => {
    const guide = getGuide(film.guide.slice("/docs/guides/".length));
    assert.equal(guide?.section, "director");
    assert.ok(guide.body.includes(film.video) && guide.body.includes(film.short));
    assert.ok(film.marks.some((m) => m.frame === film.openingFrame));

    const sheet = `grass-detail-${film.part}.csv`;
    const rows = readFileSync(new URL(sheet, base), "utf8").trimEnd().split(/\r?\n/).slice(1);
    let next = 0;
    for (const row of rows) {
      // Direction and sound are free text. Read numeric columns from either end.
      const cells = row.split(",");
      const [first, last, duration] = cells.slice(0, 3).map(Number);
      assert.equal(first, next);
      assert.ok(duration > 0 && last === first + duration - 1);
      next = last + 1;
      if (first === 834) {
        assert.equal(duration, 60);
        assert.ok(cells.slice(-15).every((v) => v === ""));
        continue;
      }
      const [sample, ...poses] = cells.slice(-15).map(Number);
      assert.ok(sample >= first && sample <= last);
      assert.ok(poses.every(Number.isFinite));
      const mark = film.marks.find((m) => m.frame === sample);
      if (mark) assert.deepEqual(poses, [...mark.wide, ...mark.portrait]);
    }
    assert.equal(next, 894);

    for (const mark of film.marks) {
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
  const assets = films.flatMap(({ part, marks }) => [
    `grass-detail-${part}.csv`,
    ...marks.flatMap(({ frame }) => [
      `part-${part}-${frame}-wide.webp`,
      `part-${part}-${frame}-portrait.webp`,
    ]),
  ]);
  assert.deepEqual(readdirSync(base).sort(), assets.sort());
});
