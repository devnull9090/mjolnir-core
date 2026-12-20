import { ArrowRight, Check, Download, RotateCcw, Users } from "lucide-react";
import { planHash, projectPool, readPlan, type Plan, type Row } from "@/lib/firefight";
import { buttonClass, caption, DifficultyField, eyebrow, Metric, panel, pretty, Select } from "./Fields";

const teams = { covenant: "Covenant", flood: "Flood", prophet: "Sacristan", sentinel: "Sentinel" };

type Candidate = ReturnType<typeof projectPool>[number];

// replaceState keeps a single history entry for edits. Notify controlled
// inputs synchronously, since replaceState does not emit a hash change.
function updatePlan(hash: string) {
  const oldURL = window.location.href;
  window.history.replaceState(null, "", hash);
  window.dispatchEvent(new HashChangeEvent("hashchange", { oldURL, newURL: window.location.href }));
}

function exportSquad(plan: Plan, selected: Candidate) {
  const data = {
    revision: 1174353, plan, ...selected,
    scope: "One candidate squad. Counts are estimates before individual choice and simulation adjustments.",
  };
  const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = `${plan.wave}-${selected.spec.row}-${plan.players}p.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function Squad({ plan, selected }: { plan: Plan; selected: Candidate }) {
  const { spec, members, normal, swarm } = selected;
  const active = members.filter((m) => !m.reasons.length).length;
  return (
    <section className={panel}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <div className={eyebrow}>{spec.wave_tag} · Row {spec.row}</div>
          <h3 className="mt-1 break-all font-mono text-base font-bold">{spec.squad_tag}</h3>
          <p className="mt-1 text-sm text-text-muted">
            {pretty(spec.team)} · {spec.placement} · {spec.blocks_dropship === "1" ? "Dropships excluded" : "No dropship exclusion"}
          </p>
        </div>
        <button className={buttonClass} onClick={() => exportSquad(plan, selected)}>
          <Download size={15} aria-hidden /> Export JSON
        </button>
      </div>
      <dl className="my-5 grid grid-cols-2 gap-4 border-y border-border py-4 sm:grid-cols-4" aria-live="polite">
        <Metric label="Bodies requested" value={normal} primary />
        <Metric label="Swarm" value={swarm} />
        <Metric label="Cells included" value={`${active} / ${members.length}`} />
        <Metric label="Spawn min / max" value={`${spec.min_spawn} / ${spec.max_spawn}`} />
      </dl>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="text-sm font-bold">Inside this squad</h4>
        <a className="inline-flex items-center gap-1 text-sm text-gold hover:underline"
          href={`#squad-cells?field=squad_tag&value=${encodeURIComponent(spec.squad_tag)}`}>
          Inspect cells <ArrowRight size={14} aria-hidden />
        </a>
      </div>
      <ul className="mt-2 divide-y divide-border">
        {members.map(({ cell, reasons }) => {
          const included = reasons.length === 0;
          return (
            <li className="flex items-start gap-3 py-3" key={cell.cell}>
              <span className={`grid h-9 w-9 shrink-0 place-items-center rounded-md border font-mono text-sm font-semibold ${
                included ? "border-gold/30 bg-gold/10 text-gold" : "border-border text-text-muted"
              }`}>{cell.normal_count}×</span>
              <div className="min-w-0 grow">
                <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                  <span className="break-all font-mono text-sm">{cell.cell_label || `Cell ${cell.cell}`}</span>
                  {included
                    ? <span className="inline-flex items-center gap-1 text-xs text-accent-green"><Check size={14} aria-hidden />Included</span>
                    : <span className="text-xs text-silver">Needs {reasons.join(" and ")}</span>}
                </div>
                <p className="mt-1 break-words text-xs leading-5 text-text-muted">
                  {cell.character_weights || "No character choice"} · {cell.weapon_weights || "No weapon choice"}
                  {cell.swarm_count !== "0" && ` · ${cell.swarm_count} swarm`}
                </p>
              </div>
            </li>
          );
        })}
      </ul>
      <p className="mt-3 text-xs leading-5 text-text-muted">
        The left column counts bodies. Each xN beside a character or weapon is a choice weight.
        Spawn limits are raw fields. Zero keeps its authored value.
      </p>
    </section>
  );
}

export function WavePlanner({ specs, cells, params }: { specs: Row[]; cells: Row[]; params: URLSearchParams }) {
  const { plan, row } = readPlan(specs, params);
  const waves = Array.from(new Set(specs.map((s) => s.wave_key)));
  const candidates = projectPool(specs, cells, plan);
  const eligible = candidates.filter((s) => !s.reasons.length);
  const excluded = candidates.filter((s) => s.reasons.length);
  const selected = eligible.find((s) => s.spec.row === row) ?? eligible[0];
  function change(values: Partial<Plan>) {
    const reset = values.wave !== undefined || values.team !== undefined;
    updatePlan(planHash({ ...plan, ...values }, reset ? "0" : row));
  }

  return (
    <div className="space-y-4">
      <section className={panel}>
        <div className="mb-4 flex items-center justify-between gap-2">
          <h2 className="font-bold">Choose a wave pool</h2>
          <button className="inline-flex items-center gap-1.5 text-sm text-text-muted hover:text-foreground"
            onClick={() => updatePlan("#planner")}>
            <RotateCcw size={14} aria-hidden /> Reset
          </button>
        </div>
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          <Select label="Pool" value={plan.wave} onChange={(wave) => {
            const factions = new Set(specs.filter((s) => s.wave_key === wave).map((s) => s.team));
            change({ wave, team: factions.has(plan.team) ? plan.team : factions.size === 1 ? [...factions][0] : "" });
          }}>
            {waves.map((key) => <option key={key} value={key}>{key}</option>)}
          </Select>
          <Select label="Faction" value={plan.team} onChange={(team) => change({ team })}>
            <option value="">All factions</option>
            {Object.entries(teams).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
          </Select>
          <DifficultyField value={plan.difficulty} onChange={(difficulty) => change({ difficulty })} />
          <Select label="Round" value={plan.round} onChange={(n) => change({ round: Number(n) })}>
            {[1, 2, 3, 4].map((n) => <option key={n} value={n}>{n === 4 ? "4 (raw bound)" : n}</option>)}
          </Select>
          <fieldset className="min-w-0">
            <legend className={caption}>Players</legend>
            <div className="mt-1.5 flex rounded-lg border border-border-bright bg-background p-0.5">
              {[1, 2, 3, 4].map((n) => (
                <button key={n} aria-pressed={plan.players === n} aria-label={`${n} player${n === 1 ? "" : "s"}`}
                  className={`min-h-9 flex-1 rounded-md text-sm font-bold ${plan.players === n ? "bg-gold text-background" : "text-silver hover:bg-surface-hover"}`}
                  onClick={() => change({ players: n })}>{n}</button>
              ))}
            </div>
          </fieldset>
          <label className="flex min-h-11 cursor-pointer items-center gap-2 self-end text-sm text-silver">
            <input type="checkbox" checked={plan.dropship} className="h-4 w-4 shrink-0 accent-gold"
              onChange={(e) => change({ dropship: e.target.checked })} />
            Hide squads that block dropships
          </label>
        </div>
        <div className="mt-5 border-t border-border pt-4">
          <label className="grid gap-2">
            <span className="flex items-center gap-2 text-sm font-semibold" aria-live="polite">
              <Users size={16} className="text-gold" aria-hidden />
              {eligible.length} of {candidates.length} squads eligible
            </span>
            {selected && (
              <select className="w-full min-w-0 rounded-lg border border-border-bright bg-background px-3 py-2.5 font-mono text-sm"
                aria-label="Candidate squad" value={selected.spec.row} onChange={(e) => updatePlan(planHash(plan, e.target.value))}>
                {eligible.map(({ spec }) => <option key={spec.row} value={spec.row}>{spec.row} · {spec.squad_tag}</option>)}
              </select>
            )}
          </label>
          {!selected && (
            <p className="mt-3 text-sm text-silver" role="status">
              {candidates.length ? "No squad passes these conditions. Review the exclusions or clear a filter."
                : "This pool has no rows for that faction. Try All factions."}
            </p>
          )}
          {excluded.length > 0 && (
            <details className="mt-3 text-sm">
              <summary className="cursor-pointer text-text-muted hover:text-foreground">
                Show {excluded.length} excluded {excluded.length === 1 ? "squad" : "squads"}
              </summary>
              <ul className="mt-2 divide-y divide-border">
                {excluded.map(({ spec, reasons }) => (
                  <li key={spec.row} className="flex flex-wrap justify-between gap-1 py-2 text-xs">
                    <span className="break-all font-mono">{spec.squad_tag}</span>
                    <span className="text-silver">{reasons.join(" · ")}</span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </div>
      </section>
      {selected && <Squad plan={plan} selected={selected} />}
      <p className="text-sm leading-relaxed text-text-muted">
        One squad per preview. Positive ranges include both ends. (0, 0) and absent difficulty flags are treated as unrestricted.
        The dropship filter removes explicit exclusions. It cannot establish that a map has a compatible ship.
        Copy the page URL to share your choices. The JSON is a planning record for modders.
      </p>
    </div>
  );
}
