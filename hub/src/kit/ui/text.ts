/**
 * Optional host-provided display text. The website also renders ChangeList
 * as a Server Component, so the English fallback must not depend on context,
 * browser APIs or a particular app's translation files.
 */
import { createElement, Fragment, type ReactNode } from "react";
import { formatBytes, formatCount, timeAgo } from "./format";

type Args = Record<string, string | number>;

export interface HubText {
  locale: string;
  t: (id: string, english: string, args?: Args) => string;
  plural: (id: string, count: number, one: string, other: string, args?: Args) => string;
  rich: (id: string, english: string, args: Record<string, ReactNode>) => ReactNode;
  categoryName: (id: string) => string;
  formatBytes: typeof formatBytes;
  formatCount: typeof formatCount;
  timeAgo: typeof timeAgo;
}

const own = (object: object, key: string) => Object.prototype.hasOwnProperty.call(object, key);

function format(text: string, args?: Args) {
  return args
    ? text.replace(/\{(\w+)\}/g, (token, key) => own(args, key) ? String(args[key]) : token)
    : text;
}

export const english: HubText = {
  locale: "en",
  t: (_id, text, args) => format(text, args),
  plural: (_id, count, one, other, args) => format(count === 1 ? one : other, { ...args, count }),
  rich: (_id, text, args) => text.split(/\{(\w+)\}/g).map((part, i) =>
    i % 2 === 0 ? part : createElement(Fragment, { key: i }, own(args, part) ? args[part] : "{" + part + "}")),
  categoryName: (id) => id,
  formatBytes,
  formatCount,
  timeAgo,
};
