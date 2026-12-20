import { useState } from "react";
import { RotateCcw } from "lucide-react";
import { waveProgress, type Progress, type Stage } from "@/lib/firefight";
import { buttonClass, caption, DifficultyField, eyebrow, inputClass, Metric, panel, Select } from "./Fields";

const example: Progress = {
  current: 9, carryover: 2, peak: 12, difficulty: "normal", stage: "ordinary", minimum: false,
  ships: [{ occupants: 5, crew: 2 }, { occupants: 1, crew: 2 }, { occupants: 0, crew: 0 }, { occupants: 0, crew: 0 }],
};

function Counter({ label, value, onChange }: { label: string; value: number; onChange: (v: number) => void }) {
  return (
    <label className="grid min-w-0 gap-1.5">
      <span className={caption}>{label}</span>
      <input type="number" min={0} max={999} step={1} inputMode="numeric" className={inputClass}
        value={value || ""} placeholder="0" onChange={(e) => onChange(Math.max(0, Math.min(999, Math.floor(Number(e.target.value) || 0))))} />
    </label>
  );
}

export function ProgressCalculator() {
  const [state, setState] = useState(example);
  const result = waveProgress(state);
  const percentage = result.fraction === null ? null : Math.round(result.fraction * 100);
  function change(patch: Partial<Progress>) {
    setState({ ...state, ...patch });
  }
  function ship(index: number, patch: Partial<Progress["ships"][number]>) {
    change({ ships: state.ships.map((s, i) => index === i ? { ...s, ...patch } : s) });
  }

  return (
    <div className="space-y-4">
      <section className={panel}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h2 className="font-bold">Enemies left until the next wave</h2>
          <button className={buttonClass} onClick={() => setState(example)}>
            <RotateCcw size={14} aria-hidden /> Reset example
          </button>
        </div>
        <p className="mb-5 mt-2 text-sm leading-relaxed text-text-muted">
          Use separate, non-swarm counts. Leave passengers out of the ground groups.
        </p>
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          <DifficultyField value={state.difficulty} onChange={(difficulty) => change({ difficulty })} />
          <Select label="Wave stage" value={state.stage} onChange={(stage) => change({ stage: stage as Stage })}>
            <option value="ordinary">Ordinary</option>
            <option value="beforeBoss">Before boss</option>
            <option value="boss">Boss</option>
          </Select>
          <label className="flex min-h-11 cursor-pointer items-center gap-2 self-end text-sm text-silver">
            <input type="checkbox" className="h-4 w-4 shrink-0 accent-gold" checked={state.minimum}
              onChange={(e) => change({ minimum: e.target.checked })} />
            Map minimum
          </label>
          <Counter label="Current" value={state.current} onChange={(current) => change({ current })} />
          <Counter label="Carryover" value={state.carryover} onChange={(carryover) => change({ carryover })} />
          <Counter label="Previous peak" value={state.peak} onChange={(peak) => change({ peak })} />
        </div>

        <dl className="mt-6 grid grid-cols-2 gap-4 rounded-lg border border-border bg-background p-4 sm:grid-cols-4" aria-live="polite">
          <Metric label="On ships" value={result.aboard} />
          <Metric label="Counted" value={result.counted} />
          <Metric label="Threshold" value={result.threshold} />
          <Metric label="Left to advance" value={result.left} primary />
        </dl>
        <div className="mb-2 mt-5 flex items-center justify-between gap-2">
          <span className={eyebrow}>Wave progress</span>
          <strong className="tabular-nums">{percentage === null ? "No peak yet" : `${percentage}%`}</strong>
        </div>
        <div className="h-2 overflow-hidden rounded-full bg-surface-hover" role="progressbar" aria-label="Wave progress"
          aria-valuenow={percentage ?? undefined} aria-valuetext={percentage === null ? "No positive peak" : undefined}>
          <div className="h-full bg-gold motion-safe:transition-[width]" style={{ width: `${percentage ?? 0}%` }} />
        </div>
        <p className="mt-3 text-sm text-silver">
          {state.current} current + {state.carryover} carryover + {result.aboard} aboard − {result.threshold} threshold.
          {" "}{result.left === 0 ? "Count met. Ship, hill and timing conditions can still delay the next wave." :
            `${result.left} left out of a peak of ${result.peak}.`}
        </p>
      </section>
      <section className={panel}>
        <h3 className="font-bold">Transport groups</h3>
        <p className="mb-4 mt-2 text-sm leading-relaxed text-text-muted">
          Subtract the crew allowance on each ship separately. A ship with fewer occupants than crew contributes zero.
        </p>
        <div className="grid gap-4 sm:grid-cols-2">
          {state.ships.map((s, i) => (
            <fieldset key={i} className="min-w-0 rounded-lg border border-border px-3 pb-3 pt-2">
              <legend className="px-1 text-sm font-semibold">Ship {i + 1} · <span className="text-gold">+{result.ships[i]}</span></legend>
              <div className="grid grid-cols-2 gap-3">
                <Counter label="Occupants" value={s.occupants} onChange={(occupants) => ship(i, { occupants })} />
                <Counter label="Crew allowance" value={s.crew} onChange={(crew) => ship(i, { crew })} />
              </div>
            </fieldset>
          ))}
        </div>
      </section>
      <p className="text-sm leading-relaxed text-text-muted">
        Enter the largest number left so far as the previous peak. The calculator uses the larger of that value
        and the current number left. Change the current group to see how a revival can move the bar back.
        Reset the peak at a wave boundary. Bonus waves use a timer.
      </p>
    </div>
  );
}
