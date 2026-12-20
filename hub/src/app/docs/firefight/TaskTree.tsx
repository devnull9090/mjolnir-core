import { ArrowRight, GitBranch } from "lucide-react";
import { mapNames, taskHash, taskTree, type Row } from "@/lib/firefight";
import { buttonClass, eyebrow, panel, Select } from "./Fields";

function title(row: Row) {
  return `#${row.task_index} · ${row.task || "Unnamed task"}`;
}

// Each step keeps its own conditions. Parent and child capacities are never
// summed, and the display order does not try to reproduce engine scheduling.
function conditions(row: Row) {
  return [
    `Priority ${row.priority}`, row.capacity,
    row.squad_group !== "none" && `Group ${row.squad_group}`,
    row.filter !== "none" && row.filter,
    row.flags !== "none" && row.flags,
  ].filter(Boolean).join(" · ");
}

function Branches({ label, rows }: { label: string; rows: Row[] }) {
  if (!rows.length) return null;
  return (
    <section className={panel}>
      <h3 className="text-base font-bold">{label} <span className="ml-2 font-mono text-sm text-gold">{rows.length}</span></h3>
      <ul className="mt-2 divide-y divide-border">
        {rows.map((row) => (
          <li key={row.task_index}>
            <a className="group flex items-center justify-between gap-3 py-3" href={taskHash(row)}>
              <span className="min-w-0">
                <span className="block break-all font-mono text-sm text-silver group-hover:text-gold">{title(row)}</span>
                <span className="mt-1 block break-words text-xs leading-relaxed text-text-muted">{conditions(row)}</span>
              </span>
              <ArrowRight size={15} className="shrink-0 text-gold" aria-hidden />
            </a>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function TaskTree({ rows, params }: { rows: Row[]; params: URLSearchParams }) {
  const tree = taskTree(rows, params);
  if (!tree) {
    return (
      <div className={panel} role="alert">
        <p className="mb-3">This map, objective and task don’t form a complete path in the CU5 table.</p>
        <a className={buttonClass} href="#tasks">Open a working example</a>
      </div>
    );
  }
  const { current, map, objective, path, children, siblings } = tree;
  const scenarios = [...new Set(rows.map((r) => r.scenario))];
  const objectives = [...new Set(map.map((r) => r.objective))];
  const pick = (row?: Row) => { if (row) window.location.hash = taskHash(row); };
  const fields = [
    ["Priority", current.priority], ["Capacity", current.capacity], ["Area references", current.area_refs],
    ["Squad group", current.squad_group], ["Filter", current.filter], ["Attitude", current.attitude],
    ["Follow", current.follow], ["Flags", current.flags], ["Command", current.command],
    ["On entry", current.entry], ["On exhaustion", current.exhaustion],
  ];
  const mapFilter = `field=scenario&value=${encodeURIComponent(current.scenario)}`;
  return (
    <div className="grid grid-cols-1 gap-4">
      <section className={panel}>
        <h2 className="flex items-center gap-2 text-lg font-bold">
          <GitBranch className="text-gold" size={19} aria-hidden /> AI task tree
        </h2>
        <p className="mt-1 text-sm leading-relaxed text-silver">
          Follow a task through its parents, then compare the other branches. These are authored conditions.
          A script or a squad’s state can change which task runs.
        </p>
        <div className="mt-4 grid grid-cols-1 gap-3 md:grid-cols-[1fr_1.6fr_1.7fr]">
          <Select label="Map" value={current.scenario} onChange={(v) => pick(rows.find((r) => r.scenario === v))}>
            {scenarios.map((s) => <option key={s} value={s}>{mapNames[s] || s}</option>)}
          </Select>
          <Select label="Objective" value={current.objective} onChange={(v) => pick(map.find((r) => r.objective === v))}>
            {objectives.map((o) => <option key={o} value={o}>{o}</option>)}
          </Select>
          <Select label={`Task (${objective.length})`} value={current.task_index}
            onChange={(v) => pick(objective.find((r) => r.task_index === v))}>
            {objective.map((r) => <option key={r.task_index} value={r.task_index}>{title(r)}</option>)}
          </Select>
        </div>
        <div className="mt-4 flex flex-wrap gap-x-5 gap-y-2 text-sm text-gold">
          <a className="hover:underline" href={`#scenarios?${mapFilter}`}>Map details</a>
          <a className="hover:underline" href={`#ai-tasks?${mapFilter}`}>All {map.length} tasks on this map</a>
        </div>
      </section>
      <div className="grid grid-cols-1 items-start gap-4 md:grid-cols-2">
        <div className="grid min-w-0 grid-cols-1 gap-4">
          <section className={panel}>
            <h3 className="font-bold">Path from the root</h3>
            <ol className="ml-2 mt-4">
              {path.map((row) => {
                const active = row === current;
                return (
                  <li key={row.task_index} className="relative border-l border-border-bright pb-5 pl-5 last:border-transparent last:pb-0">
                    <span aria-hidden className={`absolute -left-1.5 top-1 h-3 w-3 rounded-full border-2 border-gold ${active ? "bg-gold" : "bg-surface"}`} />
                    <a className={`block break-all font-mono text-sm hover:underline ${active ? "font-bold text-gold" : "text-silver"}`}
                      aria-current={active ? "step" : undefined} href={taskHash(row)}>{title(row)}</a>
                    <p className="mt-1 break-words text-xs leading-relaxed text-text-muted">{conditions(row)}</p>
                  </li>
                );
              })}
            </ol>
            {children.length === 0 && <p className="mt-4 text-xs text-text-muted">This task has no child tasks.</p>}
          </section>
          <Branches label="Child tasks" rows={children} />
        </div>
        <div className="grid min-w-0 grid-cols-1 gap-4">
          <section className={panel}>
            <p className={eyebrow}>Selected task</p>
            <h3 className="mt-2 break-all font-mono text-sm font-bold" aria-live="polite">{title(current)}</h3>
            <dl className="mt-3 divide-y divide-border text-sm">
              {fields.map(([label, value]) => (
                <div key={label} className="grid grid-cols-[2fr_3fr] items-baseline gap-3 py-1.5">
                  <dt className="text-text-muted">{label}</dt>
                  <dd className="min-w-0 break-words font-mono text-xs text-silver">{value || "—"}</dd>
                </div>
              ))}
            </dl>
            <p className="mt-3 text-xs leading-relaxed text-text-muted">
              Capacity shows the original pair. A zero bound needs a live check. Area references can overlap.
            </p>
          </section>
          <Branches label={current.parent === "none" ? "Other roots" : `Also under ${current.parent}`} rows={siblings} />
        </div>
      </div>
    </div>
  );
}
