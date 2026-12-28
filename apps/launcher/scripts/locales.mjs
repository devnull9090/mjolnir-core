// Run with pnpm locales check | export DIRECTORY | init TAG "Language name".
// Inline English is both the runtime fallback and the translation template.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const launcher = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const tagPattern = /^[a-z]{2,3}(?:-[A-Za-z0-9]{2,8})*$/;
const keyPattern = /^[a-z][a-z0-9_]*(?:\.[A-Za-z0-9_-]+)+$/;
const label = path => relative(launcher, path);
const read = path => readFileSync(path, "utf8");
const write = (path, data) => writeFileSync(path, JSON.stringify(data, null, 2) + "\n");
const object = value => value && typeof value === "object" && !Array.isArray(value);
const text = value => typeof value === "string" && value.trim().length > 0;
const tokens = value => (value.match(/\{\w+\}/g) ?? []).sort().join(", ");
const controls = /[\x00-\x08\x0b-\x1f]/;

function visit(node, inspect) {
  inspect(node);
  ts.forEachChild(node, child => visit(child, inspect));
}

function readPack(path) {
  const raw = read(path);
  const data = JSON.parse(raw); // Reject comments, trailing commas and other non-JSON syntax.
  if (!object(data)) throw Error(label(path) + " must contain a JSON object");
  // JSON.parse alone silently overwrites a translator's earlier entry.
  visit(ts.parseJsonText(path, raw), node => {
    if (!ts.isObjectLiteralExpression(node)) return;
    const seen = new Set();
    for (const property of node.properties) {
      const key = property.name.text;
      if (seen.has(key)) throw Error(label(path) + " has duplicate key " + key);
      seen.add(key);
    }
  });
  return data;
}

function* files(folder) {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) yield* files(path);
    else if (entry.isFile() && /\.tsx?$/.test(path)) yield path;
  }
}

function english(root, locales) {
  const sources = [join(root, "src"), join(root, "../../hub/src/kit/ui")];
  const messages = new Map();
  for (const dir of sources) for (const path of files(dir)) {
    const source = ts.createSourceFile(path, read(path), ts.ScriptTarget.Latest, true);
    visit(source, node => {
      if (!ts.isCallExpression(node)) return;
      const call = node.expression;
      const name = ts.isIdentifier(call) ? call.text : ts.isPropertyAccessExpression(call) ? call.name.text : "";
      if (!["t", "rich", "plural", "knownText"].includes(name)) return;
      const args = node.arguments;
      if (path === join(locales, "runtime.ts") && name === "t" && args[0]?.getText() === "id") return;
      const location = label(path) + ":" + (source.getLineAndCharacterOfPosition(node.getStart()).line + 1);
      const literal = i => {
        if (!args[i] || !ts.isStringLiteralLike(args[i])) throw Error(location + " needs a literal key and English text");
        return args[i].text;
      };
      const index = name === "knownText" ? 1 : 0;
      const key = literal(index);
      if (!keyPattern.test(key)) throw Error(location + " invalid message ID " + key);
      const value = name === "plural" ? { one: literal(2), other: literal(3) } : literal(index + 1);
      if (messages.has(key) && JSON.stringify(messages.get(key)) !== JSON.stringify(value)) {
        throw Error(location + " conflicting English for " + key);
      }
      messages.set(key, value);
    });
  }
  const sections = new Map();
  for (const key of [...messages.keys()].sort()) {
    const file = key.split(".")[0] + ".json";
    if (!sections.has(file)) sections.set(file, {});
    sections.get(file)[key] = messages.get(key);
  }
  return sections;
}

function sameKeys(where, expected, actual) {
  const missing = expected.filter(key => !actual.includes(key));
  const extra = actual.filter(key => !expected.includes(key));
  if (missing.length || extra.length) {
    throw Error([where, missing.length ? "missing " + missing.join(", ") : "",
      extra.length ? "unexpected " + extra.join(", ") : ""].filter(Boolean).join("\n"));
  }
}

function translation(where, reference, value) {
  if (object(reference)) {
    if (!object(value)) throw Error(where + " requires one and other forms");
    const extra = ["zero", "two", "few", "many"].filter(form => Object.hasOwn(value, form));
    sameKeys(where, [...Object.keys(reference), ...extra], Object.keys(value));
    for (const form of Object.keys(value)) {
      translation(where + "." + form, reference[form] ?? reference.other, value[form]);
    }
    return;
  }
  if (!text(value)) throw Error(where + " needs a non-empty string");
  if (controls.test(value)) throw Error(where + " contains an unexpected control character");
  if (tokens(reference) !== tokens(value) || /[{}]/.test(value.replace(/\{\w+\}/g, ""))) {
    throw Error(where + " expected placeholders [" + tokens(reference) + "], got [" + tokens(value) + "]");
  }
}

function check(folder, sections) {
  const actual = readdirSync(folder).filter(file => file.endsWith(".json"));
  sameKeys(label(folder), [...sections.keys()], actual);
  for (const [file, reference] of sections) {
    const path = join(folder, file);
    const messages = readPack(path);
    sameKeys(label(path), Object.keys(reference), Object.keys(messages));
    for (const [key, value] of Object.entries(reference)) {
      translation(label(path) + " " + key, value, messages[key]);
    }
  }
}

function generate(folder, sections) {
  mkdirSync(folder); // Never overwrite an existing pack, including an unfinished one.
  for (const [name, data] of sections) write(join(folder, name), data);
}

export function run([command = "check", ...args], root = launcher) {
  const locales = join(root, "src/i18n");
  const registry = join(locales, "languages.json");
  const sections = english(root, locales);
  const total = [...sections.values()].reduce((n, values) => n + Object.keys(values).length, 0);
  if (command === "export" && args.length === 1) {
    generate(resolve(args[0]), sections);
    console.log("Exported " + total + " English messages to " + args[0]);
    return;
  }
  const names = readPack(registry);
  const tags = Object.keys(names);
  const seen = new Set(["auto"]);
  const validate = (tag, name) => {
    if (!tagPattern.test(tag) || seen.has(tag.toLowerCase()) || !text(name) || /[\x00-\x1f]/.test(name)) {
      throw Error("Use a unique language tag (such as fr or pt-BR) and its name in that language");
    }
    // Intl.NumberFormat, RelativeTimeFormat etc. must accept every registered tag.
    Intl.getCanonicalLocales(tag);
    seen.add(tag.toLowerCase());
  };
  if (!names.en) throw Error("Keep the English fallback in languages.json");
  for (const tag of tags) validate(tag, names[tag]);
  if (command === "init" && args.length === 2) {
    const [tag, name] = args;
    validate(tag, name);
    const folder = join(locales, tag);
    generate(folder, sections);
    names[tag] = name.trim();
    write(registry, names);
    console.log("Translate " + total + " messages in " + label(folder) + " and run pnpm locales check.");
    return;
  }
  if (command !== "check" || args.length) throw Error('Usage: pnpm locales check | export DIRECTORY | init TAG "Language name"');
  const folders = readdirSync(locales, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name);
  sameKeys("Language folders", tags.filter(tag => tag !== "en"), folders);
  for (const tag of folders) check(join(locales, tag), sections);
  console.log("OK: " + total + " launcher messages in " + sections.size + " sections, languages " + tags.join(", "));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { run(process.argv.slice(2)); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
