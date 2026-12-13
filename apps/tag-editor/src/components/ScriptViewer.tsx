import { useEffect, useMemo, useRef, useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { useEditor } from "../stores/editor-store";
import {
  api,
  type DatumNode,
  type ScriptDecl,
  type ScriptDiagnostic,
  type ScriptSourceFile,
  type ScriptVocabulary,
  type VocabFunction,
} from "../lib/api";

/**
 * Highlight one line of HSC.
 *
 * Done here rather than with a syntax-highlighting library because HSC is small
 * enough to tokenise in a few rules, and because the two rules that matter are
 * ones a Lisp mode gets wrong: a `;` inside a string is text, not a comment,
 * and a backslash in a tag path is a literal character, not an escape.
 */
type Piece = { text: string; kind: string };

const KEYWORDS = new Set(["script", "global", "cond"]);
const SCRIPT_KINDS = new Set([
  "startup",
  "dormant",
  "continuous",
  "static",
  "command_script",
  "stub",
]);
const CONTROL = new Set([
  "begin",
  "begin_random",
  "begin_count",
  "begin_random_count",
  "if",
  "and",
  "or",
  "not",
  "set",
  "sleep",
  "sleep_until",
  "sleep_forever",
  "wake",
  "branch",
  "inspect",
]);

const CLASS_FOR: Record<string, string> = {
  comment: "text-text-dim italic",
  string: "text-accent-green",
  number: "text-accent-blue",
  keyword: "text-mjolnir-gold font-semibold",
  kind: "text-mjolnir-gold",
  control: "text-accent-blue",
  paren: "text-text-dim",
  bool: "text-accent-blue",
  plain: "text-text-secondary",
};

function highlight(line: string): Piece[] {
  const out: Piece[] = [];
  let i = 0;
  let word = "";

  const flushWord = () => {
    if (!word) return;
    let kind = "plain";
    if (KEYWORDS.has(word)) kind = "keyword";
    else if (SCRIPT_KINDS.has(word)) kind = "kind";
    else if (CONTROL.has(word)) kind = "control";
    else if (word === "true" || word === "false" || word === "none") kind = "bool";
    else if (!Number.isNaN(Number(word))) kind = "number";
    out.push({ text: word, kind });
    word = "";
  };

  while (i < line.length) {
    const c = line[i];
    if (c === ";") {
      flushWord();
      out.push({ text: line.slice(i), kind: "comment" });
      return out;
    }
    if (c === '"') {
      flushWord();
      let j = i + 1;
      while (j < line.length && line[j] !== '"') j += 1;
      out.push({ text: line.slice(i, Math.min(j + 1, line.length)), kind: "string" });
      i = j + 1;
      continue;
    }
    if (c === "(" || c === ")") {
      flushWord();
      out.push({ text: c, kind: "paren" });
      i += 1;
      continue;
    }
    if (/\s/.test(c)) {
      flushWord();
      out.push({ text: c, kind: "plain" });
      i += 1;
      continue;
    }
    word += c;
    i += 1;
  }
  flushWord();
  return out;
}

/** Rows rendered at once. A 4,449-line source file is too much for one pass. */
const WINDOW = 400;

/**
 * Where the outline last sent us.
 *
 * The nonce is what makes clicking the same entry twice scroll again, and it
 * is also why the line is not cleared once we arrive: it stays marked so it is
 * still findable after the scroll settles.
 */
type Target = { line: number; nonce: number };

/**
 * The editable view of one source file.
 *
 * A plain textarea rather than a code editor component: HSC files run to 4,449
 * lines, and the highlighted read-only view is right beside it, so what this
 * has to be is fast and predictable rather than clever. Tab inserts a tab —
 * the shipped source is tab-indented and losing focus instead would make
 * editing miserable.
 */
type CompletionItem = {
  label: string;
  kind: "fn" | "script" | "global" | "kw";
  signature: string;
};

type CallContext = {
  callee: string;
  argIndex: number;
};

const KEYWORDS_ALL = [
  "script",
  "global",
  "cond",
  "startup",
  "dormant",
  "continuous",
  "static",
  "command_script",
  "stub",
  "true",
  "false",
  "none",
];

function findTokenAtCursor(text: string, cursor: number): { start: number; prefix: string } {
  let start = cursor;
  while (start > 0 && /[A-Za-z0-9_?*\-]/.test(text[start - 1])) {
    start -= 1;
  }
  return { start, prefix: text.slice(start, cursor) };
}

function findEnclosingCall(text: string, cursor: number): CallContext | null {
  let depth = 0;
  let openAt = -1;
  for (let i = cursor - 1; i >= 0; i -= 1) {
    const ch = text[i];
    if (ch === '"') {
      // skip backwards across string literal
      i -= 1;
      while (i >= 0 && text[i] !== '"') i -= 1;
      continue;
    }
    if (ch === ")") {
      depth += 1;
    } else if (ch === "(") {
      if (depth === 0) {
        openAt = i;
        break;
      }
      depth -= 1;
    }
  }
  if (openAt < 0) return null;

  let p = openAt + 1;
  while (p < cursor && /\s/.test(text[p])) p += 1;
  const calleeStart = p;
  while (p < cursor && !/[\s()]/.test(text[p])) p += 1;
  const callee = text.slice(calleeStart, p);
  if (!callee) return null;

  // Count completed sibling expressions between end of callee and cursor.
  let argIndex = 0;
  let sub = 0;
  let inTok = false;
  for (let i = p; i < cursor; i += 1) {
    const ch = text[i];
    if (ch === '"') {
      if (sub === 0 && !inTok) inTok = true;
      i += 1;
      while (i < cursor && text[i] !== '"') i += 1;
      if (sub === 0) {
        argIndex += 1;
        inTok = false;
      }
      continue;
    }
    if (ch === ";") {
      while (i < cursor && text[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "(") {
      if (sub === 0 && inTok) {
        argIndex += 1;
        inTok = false;
      }
      sub += 1;
    } else if (ch === ")") {
      if (sub > 0) {
        sub -= 1;
        if (sub === 0) argIndex += 1;
      }
    } else if (/\s/.test(ch)) {
      if (sub === 0 && inTok) {
        argIndex += 1;
        inTok = false;
      }
    } else if (sub === 0) {
      inTok = true;
    }
  }
  return { callee, argIndex };
}

function lineOffsetRange(text: string, oneBasedLine: number): [number, number] {
  const lines = text.split("\n");
  const idx = Math.max(0, Math.min(lines.length - 1, oneBasedLine - 1));
  let offset = 0;
  for (let i = 0; i < idx; i += 1) {
    offset += lines[i].length + 1;
  }
  return [offset, offset + lines[idx].length];
}

function EditPane({
  file,
  draft,
  onChange,
  errors,
  warnings,
  vocab,
  scenarioScripts,
  scenarioGlobals,
  jumpTarget,
  onJumpLine,
}: {
  file: ScriptSourceFile;
  draft: string | undefined;
  onChange: (text: string) => void;
  errors: ScriptDiagnostic[];
  warnings: ScriptDiagnostic[];
  vocab: ScriptVocabulary | null;
  scenarioScripts: ScriptDecl[];
  scenarioGlobals: { name: string; value_type: string }[];
  jumpTarget: Target | null;
  onJumpLine: (line: number) => void;
}) {
  const text = draft ?? file.text;
  const ref = useRef<HTMLTextAreaElement | null>(null);
  const [cursor, setCursor] = useState(0);
  const [acOpen, setAcOpen] = useState(false);
  const [acIndex, setAcIndex] = useState(0);

  const fnMap = useMemo(() => {
    const m = new Map<string, VocabFunction>();
    for (const f of vocab?.functions ?? []) m.set(f.name, f);
    return m;
  }, [vocab]);

  const scriptMap = useMemo(() => {
    const m = new Map<string, ScriptDecl>();
    for (const s of scenarioScripts) m.set(s.name, s);
    return m;
  }, [scenarioScripts]);

  const completions = useMemo<CompletionItem[]>(() => {
    const items: CompletionItem[] = [];
    const seen = new Set<string>();
    for (const f of vocab?.functions ?? []) {
      if (seen.has(f.name)) continue;
      seen.add(f.name);
      const args = f.parameters.length > 0 ? f.parameters.join(" ") : f.variadic ? "..." : "";
      items.push({
        label: f.name,
        kind: "fn",
        signature: `(${f.name}${args ? ` ${args}` : ""}) -> ${f.return_type}`,
      });
    }
    for (const s of scenarioScripts) {
      if (seen.has(s.name)) continue;
      seen.add(s.name);
      items.push({
        label: s.name,
        kind: "script",
        signature: `script ${s.kind} -> ${s.return_type}${s.parameters.length ? ` (${s.parameters.join(", ")})` : ""}`,
      });
    }
    for (const g of scenarioGlobals) {
      if (seen.has(g.name)) continue;
      seen.add(g.name);
      items.push({
        label: g.name,
        kind: "global",
        signature: `global ${g.value_type}`,
      });
    }
    for (const kw of KEYWORDS_ALL) {
      if (seen.has(kw)) continue;
      seen.add(kw);
      items.push({ label: kw, kind: "kw", signature: "keyword" });
    }
    return items;
  }, [vocab, scenarioScripts, scenarioGlobals]);

  const token = useMemo(() => findTokenAtCursor(text, cursor), [text, cursor]);
  const filteredCompletions = useMemo(() => {
    if (!acOpen) return [];
    const q = token.prefix.toLowerCase();
    const list = q
      ? completions.filter((c) => c.label.toLowerCase().includes(q))
      : completions;
    return list.slice(0, 12);
  }, [acOpen, completions, token.prefix]);

  const callCtx = useMemo(() => findEnclosingCall(text, cursor), [text, cursor]);
  const signatureInfo = useMemo(() => {
    if (!callCtx) return null;
    const fn = fnMap.get(callCtx.callee);
    if (fn) {
      return {
        name: fn.name,
        params: fn.parameters,
        variadic: fn.variadic,
        returns: fn.return_type,
        activeArg: callCtx.argIndex,
        unattested: !fn.well_attested,
      };
    }
    const sc = scriptMap.get(callCtx.callee);
    if (sc) {
      return {
        name: sc.name,
        params: sc.parameters,
        variadic: false,
        returns: sc.return_type,
        activeArg: callCtx.argIndex,
        unattested: false,
      };
    }
    return null;
  }, [callCtx, fnMap, scriptMap]);

  const textRef = useRef(text);
  textRef.current = text;

  useEffect(() => {
    if (!jumpTarget || !ref.current) return;
    const el = ref.current;
    const [from, to] = lineOffsetRange(textRef.current, jumpTarget.line);
    el.focus();
    el.setSelectionRange(from, to);
    setCursor(from);
    const lineHeight = 17.4;
    el.scrollTop = Math.max(0, (jumpTarget.line - 6) * lineHeight);
  }, [jumpTarget]);

  function acceptCompletion(item: CompletionItem) {
    const el = ref.current;
    const nextText = `${text.slice(0, token.start)}${item.label}${text.slice(cursor)}`;
    const nextPos = token.start + item.label.length;
    onChange(nextText);
    setAcOpen(false);
    setAcIndex(0);
    requestAnimationFrame(() => {
      if (!el) return;
      el.focus();
      el.setSelectionRange(nextPos, nextPos);
      setCursor(nextPos);
    });
  }

  return (
    <div className="relative flex min-h-0 flex-1 flex-col">
      <div className="relative flex min-h-0 flex-1 flex-col">
        <textarea
          ref={ref}
          value={text}
          spellCheck={false}
          onClick={(e) => setCursor(e.currentTarget.selectionStart)}
          onKeyUp={(e) => setCursor(e.currentTarget.selectionStart)}
          onChange={(e) => {
            const val = e.target.value;
            const pos = e.target.selectionStart;
            onChange(val);
            setCursor(pos);
            const tok = findTokenAtCursor(val, pos);
            if (tok.prefix.length >= 2) {
              setAcOpen(true);
              setAcIndex(0);
            } else if (tok.prefix.length === 0) {
              setAcOpen(false);
            }
          }}
          onKeyDown={(e) => {
            if (e.ctrlKey && e.code === "Space") {
              e.preventDefault();
              setAcOpen(true);
              setAcIndex(0);
              return;
            }
            if (acOpen && filteredCompletions.length > 0) {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setAcIndex((i) => (i + 1) % filteredCompletions.length);
                return;
              }
              if (e.key === "ArrowUp") {
                e.preventDefault();
                setAcIndex(
                  (i) => (i - 1 + filteredCompletions.length) % filteredCompletions.length,
                );
                return;
              }
              if (e.key === "Enter" || e.key === "Tab") {
                e.preventDefault();
                acceptCompletion(
                  filteredCompletions[acIndex] ?? filteredCompletions[0],
                );
                return;
              }
              if (e.key === "Escape") {
                e.preventDefault();
                setAcOpen(false);
                return;
              }
            }
            if (e.key === "Tab") {
              e.preventDefault();
              const el = e.currentTarget;
              const { selectionStart: from, selectionEnd: to } = el;
              onChange(`${text.slice(0, from)}\t${text.slice(to)}`);
              requestAnimationFrame(() => {
                el.selectionStart = el.selectionEnd = from + 1;
                setCursor(from + 1);
              });
            }
          }}
          className="min-h-0 flex-1 resize-none bg-surface-primary p-3 font-mono text-[12px] leading-[1.45] text-text-secondary outline-none"
        />

        {acOpen && filteredCompletions.length > 0 && (
          <div className="absolute bottom-2 left-3 z-20 w-[34rem] max-w-[90%] border border-mjolnir-gold/60 bg-surface-card shadow-2xl">
            <div className="flex items-center justify-between border-b border-border-subtle px-2.5 py-1 font-mono text-[10px] text-text-dim">
              <span>HSC Autocomplete ({token.prefix || "all"})</span>
              <span>↑/↓ · Enter/Tab accept · Esc close</span>
            </div>
            <div className="max-h-52 overflow-auto">
              {filteredCompletions.map((item, i) => (
                <button
                  key={item.label}
                  type="button"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    acceptCompletion(item);
                  }}
                  className={`flex w-full items-center gap-2 px-2.5 py-1 text-left font-mono text-[11px] ${
                    i === acIndex
                      ? "bg-mjolnir-gold/15 text-text-primary"
                      : "text-text-secondary hover:bg-surface-hover"
                  }`}
                >
                  <span
                    className={`w-11 shrink-0 text-[9px] uppercase ${
                      item.kind === "fn"
                        ? "text-accent-blue"
                        : item.kind === "script"
                          ? "text-mjolnir-gold"
                          : item.kind === "global"
                            ? "text-accent-green"
                            : "text-text-dim"
                    }`}
                  >
                    {item.kind}
                  </span>
                  <span className="shrink-0 font-semibold">{item.label}</span>
                  <span className="min-w-0 flex-1 truncate text-[10px] text-text-dim">
                    {item.signature}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}
      </div>

      <div className="flex items-center gap-2 border-t border-border-subtle bg-surface-secondary/50 px-3 py-1 font-mono text-[11px]">
        {signatureInfo ? (
          <>
            <span className="text-mjolnir-gold">({signatureInfo.name}</span>
            {signatureInfo.params.map((p, idx) => (
              <span
                key={idx}
                className={
                  idx === signatureInfo.activeArg
                    ? "bg-mjolnir-gold/20 px-1 text-text-primary underline"
                    : "text-text-dim"
                }
              >
                {p}
              </span>
            ))}
            {signatureInfo.variadic && <span className="text-text-dim">…</span>}
            <span className="text-mjolnir-gold">)</span>
            <span className="text-text-dim">→ {signatureInfo.returns}</span>
            {signatureInfo.unattested && (
              <span className="text-[10px] text-text-dim">(single call-site)</span>
            )}
          </>
        ) : (
          <span className="text-[10px] text-text-dim">
            Ctrl+Space for autocomplete · Tab indents
          </span>
        )}
      </div>

      {(errors.length > 0 || warnings.length > 0) && (
        <div className="max-h-32 shrink-0 overflow-auto border-t border-border-subtle bg-surface-card">
          {errors.map((e, i) => (
            <button
              key={`e-${i}`}
              type="button"
              onClick={() => onJumpLine(e.line)}
              className="block w-full bg-accent-red/5 px-3 py-0.5 text-left font-mono text-[11px] text-accent-red hover:bg-accent-red/15"
            >
              error · line {e.line}: {e.message}
            </button>
          ))}
          {warnings.map((w, i) => (
            <button
              key={`w-${i}`}
              type="button"
              onClick={() => onJumpLine(w.line)}
              className="block w-full px-3 py-0.5 text-left font-mono text-[11px] text-mjolnir-gold hover:bg-mjolnir-gold/10"
            >
              warn · line {w.line}: {w.message}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

function SourcePane({ file, target }: { file: ScriptSourceFile; target: Target | null }) {
  const lines = useMemo(() => file.text.split("\n"), [file.text]);
  const [shown, setShown] = useState(WINDOW);
  const rowRef = useRef<HTMLDivElement | null>(null);

  // A new file starts at the top with a fresh budget.
  useEffect(() => {
    setShown(WINDOW);
  }, [file.name]);

  // Jumping past the rendered window has to grow it first, or there is nothing
  // to scroll to; the effect then runs again with the row present.
  useEffect(() => {
    if (target === null) return;
    if (target.line > shown) {
      setShown(Math.min(lines.length, target.line + WINDOW));
      return;
    }
    rowRef.current?.scrollIntoView({ block: "center" });
  }, [target, shown, lines.length]);

  const visible = lines.slice(0, shown);

  return (
    <div className="min-h-0 flex-1 overflow-auto bg-surface-primary">
      <pre className="min-w-max font-mono text-[12px] leading-[1.45]">
        {visible.map((line, n) => {
          const number = n + 1;
          const isTarget = target?.line === number;
          return (
            <div
              key={number}
              ref={isTarget ? rowRef : undefined}
              className={`flex ${isTarget ? "bg-mjolnir-gold/15" : ""}`}
            >
              <span className="sticky left-0 w-14 shrink-0 select-none border-r border-border-subtle bg-surface-primary px-2 text-right text-text-dim">
                {number}
              </span>
              <code className="px-3 whitespace-pre">
                {highlight(line).map((p, k) => (
                  <span key={k} className={CLASS_FOR[p.kind] ?? CLASS_FOR.plain}>
                    {p.text}
                  </span>
                ))}
              </code>
            </div>
          );
        })}
      </pre>
      {shown < lines.length && (
        <div className="border-t border-border-subtle p-3 text-center">
          <button
            type="button"
            onClick={() => setShown((s) => Math.min(lines.length, s + WINDOW * 4))}
            className="border border-border-subtle px-3 py-1 font-mono text-[11px] text-text-secondary hover:bg-surface-hover"
          >
            Show more — {lines.length - shown} of {lines.length} lines remaining
          </button>
        </div>
      )}
    </div>
  );
}

/** Scripts and globals, filterable, each jumping to its declaration. */
function Outline({
  scripts,
  onPick,
}: {
  scripts: ScriptDecl[];
  onPick: (file: string | null, line: number | null) => void;
}) {
  const globals = useEditor((s) => s.scripts?.globals ?? []);
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();

  const matchedScripts = scripts.filter((s) => !q || s.name.toLowerCase().includes(q));
  const matchedGlobals = globals.filter((g) => !q || g.name.toLowerCase().includes(q));

  return (
    <aside className="flex w-72 shrink-0 flex-col border-r border-border-subtle">
      <div className="border-b border-border-subtle p-2">
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Filter scripts and globals"
          className="w-full border border-border-subtle bg-surface-primary px-2 py-1 font-mono text-[11px] text-text-primary placeholder:text-text-dim"
        />
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        <div className="px-2 pt-2 font-mono text-[10px] uppercase tracking-wider text-text-dim">
          scripts · {matchedScripts.length}
        </div>
        {matchedScripts.map((s, i) => (
          <button
            key={`${s.name}-${i}`}
            type="button"
            onClick={() => onPick(s.file, s.line)}
            disabled={s.line === null}
            title={
              s.line === null
                ? `${s.name} — no source declares this; it is compiler-generated`
                : `(script ${s.kind}${s.kind === "static" || s.kind === "stub" ? ` ${s.return_type}` : ""} ${s.name}${
                    s.parameters.length ? ` — ${s.parameters.join(", ")}` : ""
                  })`
            }
            className={`block w-full truncate px-2 py-0.5 text-left font-mono text-[11px] ${
              s.line === null
                ? "cursor-default text-text-dim"
                : "text-text-secondary hover:bg-surface-hover"
            }`}
          >
            <span className="text-mjolnir-gold">{s.kind.slice(0, 4)}</span> {s.name}
          </button>
        ))}
        <div className="px-2 pt-3 font-mono text-[10px] uppercase tracking-wider text-text-dim">
          globals · {matchedGlobals.length}
        </div>
        {matchedGlobals.map((g, i) => (
          <button
            key={`${g.name}-${i}`}
            type="button"
            onClick={() => onPick(g.file, g.line)}
            disabled={g.line === null}
            title={g.initializer}
            className={`block w-full truncate px-2 py-0.5 text-left font-mono text-[11px] ${
              g.line === null
                ? "cursor-default text-text-dim"
                : "text-text-secondary hover:bg-surface-hover"
            }`}
          >
            <span className="text-accent-blue">{g.value_type}</span> {g.name}
          </button>
        ))}
      </div>
    </aside>
  );
}

export function ScriptViewer() {
  const scripts = useEditor((s) => s.scripts);
  const loading = useEditor((s) => s.scriptsLoading);
  const error = useEditor((s) => s.scriptsError);
  const activeFile = useEditor((s) => s.scriptFile);
  const setScriptFile = useEditor((s) => s.setScriptFile);
  const loadScripts = useEditor((s) => s.loadScripts);
  const exportScript = useEditor((s) => s.exportScript);
  const tag = useEditor((s) => s.tag);
  const selectedTag = useEditor((s) => s.selectedTag);
  const drafts = useEditor((s) => s.scriptDrafts);
  const report = useEditor((s) => s.scriptReport);
  const compiling = useEditor((s) => s.scriptCompiling);
  const editScript = useEditor((s) => s.editScript);
  const compileScripts = useEditor((s) => s.compileScripts);
  const applyScripts = useEditor((s) => s.applyScripts);
  const revertScripts = useEditor((s) => s.revertScripts);
  const discardScriptDrafts = useEditor((s) => s.discardScriptDrafts);
  const [target, setTarget] = useState<Target | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);
  const [tab, setTab] = useState<"source" | "datums">("source");
  const [vocab, setVocab] = useState<ScriptVocabulary | null>(null);
  const [datums, setDatums] = useState<DatumNode[] | null>(null);
  const [datumQuery, setDatumQuery] = useState("");

  useEffect(() => {
    void api.scriptVocabulary().then(setVocab).catch(() => {});
  }, []);

  useEffect(() => {
    if (tab !== "datums" || selectedTag === null) return;
    let stale = false;
    void api
      .scriptDatums(selectedTag, 2000)
      .then((rows) => {
        if (!stale) setDatums(rows);
      })
      .catch(() => {
        if (!stale) setDatums([]);
      });
    return () => {
      stale = true;
    };
  }, [tab, selectedTag, scripts?.edited]);

  const dirty = Object.keys(drafts).length > 0;

  // Compile a beat after typing stops, so diagnostics keep up without
  // recompiling a 4,000-line file on every keystroke.
  useEffect(() => {
    if (!dirty) return;
    const t = setTimeout(() => void compileScripts(), 500);
    return () => clearTimeout(t);
  }, [drafts, dirty, compileScripts]);

  useEffect(() => {
    void loadScripts();
  }, [loadScripts, tag?.path]);

  if (loading) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center text-sm text-text-dim">
        Reading the scenario's script…
      </div>
    );
  }
  if (error) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center px-8 text-center text-sm text-accent-red">
        {error}
      </div>
    );
  }
  if (!scripts) return null;

  const file =
    scripts.source_files.find((f) => f.name === activeFile) ?? scripts.source_files[0];

  async function onExport() {
    if (!file) return;
    const dest = await save({
      defaultPath: `${file.name}.hsc`,
      filters: [{ name: "Blam script", extensions: ["hsc"] }],
    });
    if (!dest) return;
    const bytes = await exportScript(dest, file.name);
    if (bytes !== null) setNote(`Wrote ${bytes.toLocaleString()} bytes to ${dest}`);
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="border-b border-border-subtle px-4 py-2">
        <div className="flex flex-wrap items-center gap-3">
          <span className="font-mono text-[11px] text-text-dim">
            {scripts.scripts.length} scripts · {scripts.globals.length} globals ·{" "}
            {scripts.expressions.toLocaleString()} expressions ·{" "}
            {scripts.references.length} referenced tags
          </span>
          <div className="ml-auto flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setTab("source")}
              className={`border px-2 py-0.5 text-[11px] ${
                tab === "source"
                  ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
                  : "border-border-subtle text-text-secondary hover:bg-surface-hover"
              }`}
            >
              Source
            </button>
            <button
              type="button"
              onClick={() => setTab("datums")}
              className={`border px-2 py-0.5 text-[11px] ${
                tab === "datums"
                  ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
                  : "border-border-subtle text-text-secondary hover:bg-surface-hover"
              }`}
            >
              Datums
            </button>
            <button
              type="button"
              onClick={() => {
                setTab("source");
                setEditing((v) => !v);
              }}
              disabled={!file || file.name.startsWith("<")}
              title={
                file?.name.startsWith("<")
                  ? "Decompiled output is a rendering of the tree, not source the scenario carries"
                  : "Edit this file and compile it into the scenario"
              }
              className={`border px-2 py-0.5 text-[11px] ${
                editing
                  ? "border-mjolnir-gold/60 bg-mjolnir-gold/10 text-mjolnir-gold"
                  : "border-border-subtle text-text-secondary hover:bg-surface-hover"
              } disabled:text-text-dim`}
            >
              {editing ? "Editing" : "Edit"}
            </button>
            <button
              type="button"
              onClick={onExport}
              disabled={!file}
              className="border border-border-subtle px-2 py-0.5 text-[11px] text-text-secondary hover:bg-surface-hover disabled:text-text-dim"
            >
              Export .hsc
            </button>
          </div>
        </div>

        {!scripts.has_source && (
          <p className="mt-2 border-l-2 border-mjolnir-gold/60 bg-mjolnir-gold/5 px-2 py-1 text-[11px] text-text-secondary">
            This scenario ships no script source. What follows was decompiled from the
            compiled expression tree: comments are gone, and any <code>cond</code> in the
            original now reads as nested <code>if</code>.
          </p>
        )}

        <div className="mt-2 flex flex-wrap gap-1">
          {scripts.source_files.map((f) => (
            <button
              key={f.name}
              type="button"
              onClick={() => {
                setScriptFile(f.name);
                setTarget(null);
              }}
              title={`${f.lines.toLocaleString()} lines · ${f.bytes.toLocaleString()} bytes${
                f.flags.length ? ` · ${f.flags.join(", ")}` : ""
              }`}
              className={`border px-2 py-0.5 font-mono text-[11px] ${
                f.name === file?.name
                  ? "border-mjolnir-gold/60 text-mjolnir-gold"
                  : "border-border-subtle text-text-dim hover:bg-surface-hover"
              }`}
            >
              {f.name}
            </button>
          ))}
        </div>

        {(dirty || scripts.edited) && (
          <div className="mt-2 flex flex-wrap items-center gap-2 border-t border-border-subtle pt-2">
            <span
              className={`font-mono text-[11px] ${
                compiling
                  ? "text-text-dim"
                  : report && !report.ok
                    ? "text-accent-red"
                    : "text-accent-green"
              }`}
            >
              {compiling
                ? "compiling…"
                : report
                  ? report.ok
                    ? `compiles · ${report.scripts} scripts, ${report.globals} globals, ${report.expressions.toLocaleString()} expressions`
                    : `${report.errors.length} error${report.errors.length === 1 ? "" : "s"}`
                  : dirty
                    ? "edited"
                    : "applied to the mod"}
            </span>
            {report && report.ok && report.warnings.length > 0 && (
              <span
                className="font-mono text-[11px] text-mjolnir-gold"
                title={report.warnings
                  .slice(0, 12)
                  .map((w) => `line ${w.line}: ${w.message}`)
                  .join("\n")}
              >
                {report.warnings.length} warning
                {report.warnings.length === 1 ? "" : "s"}
              </span>
            )}

            {report?.ok && report.dropped.length > 0 && (
              <span
                className="font-mono text-[11px] text-accent-red"
                title={
                  "These scripts are in the scenario but not in any source file, so " +
                  "rebuilding removes them. AI task fragments call scripts by name, " +
                  "so a missing one can break behaviour elsewhere.\n\n" +
                  report.dropped.slice(0, 20).join("\n")
                }
              >
                drops {report.dropped.length} script
                {report.dropped.length === 1 ? "" : "s"}
              </span>
            )}

            <button
              type="button"
              disabled={!dirty || compiling || (report != null && !report.ok)}
              onClick={async () => {
                const ok = await applyScripts();
                setNote(ok ? "Compiled into the mod." : null);
              }}
              title={
                report && !report.ok
                  ? "Fix the errors first"
                  : "Compile this script into the scenario and record it in the mod"
              }
              className="ml-auto border border-accent-green/50 px-2 py-0.5 text-[11px] text-accent-green hover:bg-accent-green/10 disabled:border-border-subtle disabled:text-text-dim"
            >
              Apply to mod
            </button>
            {dirty && (
              <button
                type="button"
                onClick={() => {
                  discardScriptDrafts();
                  setNote(null);
                }}
                className="border border-border-subtle px-2 py-0.5 text-[11px] text-text-secondary hover:bg-surface-hover"
              >
                Discard changes
              </button>
            )}
            {scripts.edited && !dirty && (
              <button
                type="button"
                onClick={async () => {
                  await revertScripts();
                  setNote("Restored the script the game ships.");
                }}
                className="border border-border-subtle px-2 py-0.5 text-[11px] text-text-secondary hover:bg-surface-hover"
              >
                Revert to shipped
              </button>
            )}
          </div>
        )}

        {note && <p className="mt-2 font-mono text-[11px] text-accent-green">{note}</p>}
      </header>

      {tab === "datums" ? (
        <DatumInspector
          datums={datums}
          query={datumQuery}
          onQuery={setDatumQuery}
          onJumpLine={(line) => {
            setTab("source");
            setTarget({ line, nonce: Date.now() });
          }}
        />
      ) : (
        <div className="flex min-h-0 flex-1">
          <Outline
            scripts={scripts.scripts}
            onPick={(f, line) => {
              if (f) setScriptFile(f);
              setTarget(line === null ? null : { line, nonce: Date.now() });
              setNote(null);
            }}
          />
          {file ? (
            editing && !file.name.startsWith("<") ? (
              <EditPane
                file={file}
                draft={drafts[file.name]}
                onChange={(text) => editScript(file.name, text)}
                errors={report?.errors ?? []}
                warnings={report?.warnings ?? []}
                vocab={vocab}
                scenarioScripts={scripts.scripts}
                scenarioGlobals={scripts.globals}
                jumpTarget={target}
                onJumpLine={(line) => setTarget({ line, nonce: Date.now() })}
              />
            ) : (
              <SourcePane file={file} target={target} />
            )
          ) : (
            <div className="flex min-h-0 flex-1 items-center justify-center text-sm text-text-dim">
              This scenario carries no script.
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function DatumInspector({
  datums,
  query,
  onQuery,
  onJumpLine,
}: {
  datums: DatumNode[] | null;
  query: string;
  onQuery: (q: string) => void;
  onJumpLine: (line: number) => void;
}) {
  const q = query.trim().toLowerCase();
  const rows = useMemo(() => {
    if (!datums) return [];
    if (!q) return datums;
    return datums.filter(
      (d) =>
        d.op_name.toLowerCase().includes(q) ||
        d.value_type.toLowerCase().includes(q) ||
        d.expr_type.toLowerCase().includes(q) ||
        d.preview.toLowerCase().includes(q) ||
        String(d.index).includes(q),
    );
  }, [datums, q]);

  if (!datums) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center font-mono text-xs text-text-dim">
        Loading syntax datum table…
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-3 border-b border-border-subtle px-4 py-2 font-mono text-xs">
        <input
          value={query}
          onChange={(e) => onQuery(e.target.value)}
          placeholder="Filter syntax datums by opcode, name, type, preview…"
          className="w-80 border border-border-subtle bg-surface-secondary px-2.5 py-1 text-text-primary outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
        />
        <span className="text-[11px] text-text-dim">
          {rows.length.toLocaleString()} / {datums.length.toLocaleString()} live datums shown
        </span>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        <table className="w-full border-collapse font-mono text-[11px]">
          <thead className="sticky top-0 bg-surface-card text-[10px] uppercase tracking-wider text-text-dim">
            <tr>
              <th className="px-3 py-1.5 text-left font-normal">#</th>
              <th className="px-2 py-1.5 text-left font-normal">line</th>
              <th className="px-2 py-1.5 text-left font-normal">kind</th>
              <th className="px-2 py-1.5 text-left font-normal">type</th>
              <th className="px-2 py-1.5 text-left font-normal">op / symbol</th>
              <th className="px-2 py-1.5 text-left font-normal">child</th>
              <th className="px-2 py-1.5 text-left font-normal">next</th>
              <th className="px-2 py-1.5 text-left font-normal">preview</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((d) => (
              <tr
                key={d.index}
                className="border-t border-border-subtle/40 hover:bg-surface-hover/50"
              >
                <td className="px-3 py-1 text-text-dim">{d.index}</td>
                <td className="px-2 py-1">
                  {d.line > 0 ? (
                    <button
                      type="button"
                      onClick={() => onJumpLine(d.line)}
                      className="text-accent-blue hover:underline"
                    >
                      {d.line}
                    </button>
                  ) : (
                    <span className="text-text-dim">—</span>
                  )}
                </td>
                <td className="px-2 py-1 text-mjolnir-gold">{d.expr_type}</td>
                <td className="px-2 py-1 text-text-dim">{d.value_type}</td>
                <td className="px-2 py-1 text-text-primary">
                  {d.op_name || `op#${d.opcode}`}
                </td>
                <td className="px-2 py-1 text-text-dim">{d.child ?? "—"}</td>
                <td className="px-2 py-1 text-text-dim">{d.next ?? "—"}</td>
                <td className="max-w-[20rem] truncate px-2 py-1 text-text-secondary" title={d.preview}>
                  {d.preview}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
