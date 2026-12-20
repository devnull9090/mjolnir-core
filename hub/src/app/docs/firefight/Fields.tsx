import type { ReactNode } from "react";
import { difficulties, type Difficulty } from "@/lib/firefight";

export const inputClass = "min-w-0 w-full rounded-lg border border-border-bright bg-background px-3 py-2.5 text-sm text-foreground";
export const buttonClass = "inline-flex items-center justify-center gap-1.5 rounded-lg border border-border-bright px-3 py-2 text-sm text-silver hover:bg-surface-hover hover:text-foreground disabled:pointer-events-none disabled:opacity-40";
export const caption = "text-xs font-semibold text-silver";
export const panel = "rounded-xl border border-border bg-surface p-4 sm:p-5";
export const eyebrow = "font-mono text-xs font-medium uppercase tracking-wider text-gold";

export function pretty(s: string) {
  return s.replaceAll("_", " ").replace(/^./, (c) => c.toUpperCase());
}

export function Select({ label, value, onChange, children }: {
  label: string; value: string | number; onChange: (value: string) => void; children: ReactNode;
}) {
  return (
    <label className="grid min-w-0 gap-1.5">
      <span className={caption}>{label}</span>
      <select className={inputClass} value={value} onChange={(e) => onChange(e.target.value)}>
        {children}
      </select>
    </label>
  );
}

export function DifficultyField({ value, onChange }: { value: Difficulty; onChange: (v: Difficulty) => void }) {
  return (
    <Select label="Difficulty" value={value} onChange={(v) => onChange(v as Difficulty)}>
      {difficulties.map((d) => <option key={d} value={d}>{pretty(d)}</option>)}
    </Select>
  );
}

export function Metric({ label, value, primary }: { label: string; value: ReactNode; primary?: boolean }) {
  return (
    <div className="min-w-0">
      <dt className="text-xs font-medium text-text-muted">{label}</dt>
      <dd className={`mt-1 text-2xl font-bold tabular-nums ${primary ? "text-gold" : ""}`}>{value}</dd>
    </div>
  );
}
