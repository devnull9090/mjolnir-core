import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { run } from "./locales.mjs";

function fixture(t) {
  const work = mkdtempSync(join(tmpdir(), "mjolnir-locales-"));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const launcher = join(work, "apps/launcher");
  const folder = join(launcher, "src/i18n");
  const kit = join(work, "hub/src/kit/ui");
  mkdirSync(folder, { recursive: true });
  mkdirSync(kit, { recursive: true });
  writeFileSync(join(folder, "languages.json"), '{"en": "English"}');
  writeFileSync(join(launcher, "src/View.tsx"), [
    '// t("menu.ignore", "Ignored")',
    't("menu.play", "Play {map}")',
    'plural("menu.mods", installed.length, "{count} mod", "{count} mods")',
    'rich("menu.open", "Open {link}")',
    'knownText(name, "menu.name", "Language")',
  ].join("\n"));
  writeFileSync(join(kit, "Button.tsx"), 'labels.t("kit.button", "View")');
  return { folder, work, run: (...args) => run(args, launcher) };
}

test("export and register a pack without overwriting a translator's work", t => {
  const { folder, work, run } = fixture(t);
  const read = path => JSON.parse(readFileSync(path, "utf8"));
  const base = join(work, "reference");
  run("export", base);
  assert.deepEqual(read(join(base, "menu.json")), {
    "menu.mods": { one: "{count} mod", other: "{count} mods" },
    "menu.name": "Language",
    "menu.open": "Open {link}",
    "menu.play": "Play {map}",
  });
  assert.equal(read(join(base, "kit.json"))["kit.button"], "View");
  run("init", "fr", "Français");
  assert.equal(read(join(folder, "languages.json")).fr, "Français");
  const path = join(folder, "fr/menu.json");
  const messages = read(path);
  messages["menu.play"] = "{map} – jouer";
  writeFileSync(path, JSON.stringify(messages));
  run("check");
  for (const tag of ["fr", "en", "auto", "../fr", "fr_CA"]) {
    assert.throws(() => run("init", tag, "Other"));
  }
  assert.throws(() => run("export", join(folder, "fr")));
  assert.deepEqual(read(path), messages);
});

test("reject incomplete packs, duplicate keys, malformed placeholders and changed plural forms", t => {
  const { folder, run } = fixture(t);
  run("init", "pt-BR", "Português");
  assert.throws(() => run("init", "pt-br", "Other"));
  const file = join(folder, "pt-BR/menu.json");
  const raw = readFileSync(file, "utf8");
  writeFileSync(file, raw.replace('"one"', '"many": "{count} mods", "one"'));
  run("check");
  for (const [bad, error] of [
    [raw.replace('"menu.name"', '"menu.play"'), /duplicate/],
    [raw.replace("menu.name", "menu.title"), /missing menu.name/],
    [raw.replace("Language", ""), /non-empty/],
    [raw.replace("Language", "\\u0000"), /control/],
    [raw.replace("{map}", "{name}"), /placeholders/],
    [raw.replace("{map}", "{map} {map}"), /placeholders/],
    [raw.replace("Language", "{bad key}"), /placeholders/],
    [raw.replace('"one"', '"few"'), /missing one/],
    [raw.replace('"one"', '"zero": "None", "one"'), /placeholders/],
    [raw.replace('"one"', '"others": "{count} mods", "one"'), /unexpected others/],
  ]) {
    writeFileSync(file, bad);
    assert.throws(() => run("check"), error);
  }
});
