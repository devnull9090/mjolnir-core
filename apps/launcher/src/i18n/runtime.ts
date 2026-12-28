import { createElement, Fragment, useSyncExternalStore, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import names from "./languages.json";
import { selectPlural, type PluralForms } from "./plurals";

type Message = string | PluralForms;
type Messages = Record<string, Message>;
type Args = Record<string, string | number>;
export const languages: Record<string, string> = names;
const key = "mjolnir.launcher.language";
const subscribers = new Set<() => void>();
const own = (object: object, name: string) => Object.prototype.hasOwnProperty.call(object, name);

// Only bundled data files are used. The UI still works in English while
// developing a new pack or when individual entries have not been translated.
const packs = new Map<string, Messages>();
for (const [file, messages] of Object.entries(import.meta.glob<Messages>("./*/*.json", { eager: true, import: "default" }))) {
  const tag = file.split("/")[1];
  const pack = packs.get(tag) ?? Object.create(null);
  Object.assign(pack, messages);
  packs.set(tag, pack);
}

// A player may be trying to leave a language they can't read. Include the
// setting label from every pack and the names people use for their language.
export const languageSearchTerms = [
  "language", ...Object.values(languages), ...Array.from(packs.values(), pack => pack["shell.language"]),
].join(" ");

function readChoice() {
  try {
    const value = localStorage.getItem(key);
    if (value && own(languages, value)) return value;
  } catch { /* Browser storage can be disabled. */ }
  return "auto";
}

export function resolveLanguage(language: string): string {
  const normalized = language.replace(/_/g, "-").toLowerCase();
  const supported = Object.keys(languages);
  const exact = supported.find(tag => tag.toLowerCase() === normalized);
  return exact ?? supported.find(tag => tag.split("-")[0] === normalized.split("-")[0]) ?? "en";
}

let choice = readChoice();
let system = resolveLanguage(navigator.language);
export function getLocale() { return choice === "auto" ? system : choice; }
const subscribe = (notify: () => void) => {
  subscribers.add(notify);
  return () => { subscribers.delete(notify); };
};
export function useLocale() { return useSyncExternalStore(subscribe, getLocale); }
export function useLanguageChoice() { return useSyncExternalStore(subscribe, () => choice); }

function notify() {
  document.documentElement.lang = getLocale();
  document.title = t("shell.title", "MJOLNIR Core Launcher");
  for (const listener of subscribers) listener();
}

export function setLanguage(value: string): boolean {
  if (value !== "auto" && !own(languages, value)) return false;
  choice = value;
  notify();
  try {
    if (value === "auto") localStorage.removeItem(key);
    else localStorage.setItem(key, value);
    return true;
  } catch {
    return false;
  }
}

async function detectSystemLanguage() {
  // WebView2's preferred web language can differ from the Windows display
  // language. Browsers and earlier desktop builds use navigator.language.
  const native = await invoke<string | null>("system_ui_language").catch(() => null);
  system = resolveLanguage(native || navigator.language);
  notify();
}

export async function initializeLanguage() {
  window.addEventListener("languagechange", detectSystemLanguage);
  window.addEventListener("storage", event => {
    if (event.key === key || event.key === null) {
      choice = readChoice();
      notify();
    }
  });
  await detectSystemLanguage();
}

function message(id: string, english: string): string {
  const value = packs.get(getLocale())?.[id];
  return typeof value === "string" && value ? value : english;
}

function interpolate(template: string, args?: Args) {
  if (!args) return template;
  return template.replace(/\{(\w+)\}/g, (original, name: string) =>
    own(args, name) ? String(args[name]) : original);
}

export function t(id: string, english: string, args?: Args): string {
  return interpolate(message(id, english), args);
}

export function plural(id: string, count: number, one: string, other: string, args?: Args): string {
  const locale = getLocale();
  const template = selectPlural(locale, count, packs.get(locale)?.[id], one, other);
  return interpolate(template, { ...args, count });
}

// React escapes all strings. Translators can move a link or emphasized
// value within a sentence, without providing markup or executable code.
export function rich(id: string, english: string, args: Record<string, ReactNode>): ReactNode {
  return message(id, english).split(/\{(\w+)\}/g).map((part, index) => {
    if (index % 2 === 0) return part;
    return createElement(Fragment, { key: index }, own(args, part) ? args[part] : "{"+part+"}");
  });
}

// Match the exact bundled revision. Community descriptions and overrides
// remain in the author's own words even if the technical ID is familiar.
export function knownText(source: string, id: string, english: string) {
  return source === english ? t(id, english) : source;
}
