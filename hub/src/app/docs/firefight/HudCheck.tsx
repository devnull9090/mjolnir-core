import type { HudSnapshot } from "@/lib/firefight-check";
import { eyebrow, Metric, panel } from "./Fields";

export function HudCheck({ data, source }: { data: HudSnapshot; source: string }) {
  const { check: d } = data;
  const counters = [
    ["Unseated kill events", d.kill], ["Unseated death events", d.death], ["Bot events excluded", d.bot],
    ["Missing body", d.absent], ["Unknown unit class", d.unknown], ["Player controlled", d.controlled],
    ["Read errors", d.unreadable], ["Object IDs", d.handles], ["Address only", d.addresses],
    ["Repeat kills", d.duplicates], ["Hints without a verified body", d.withoutBody], ["Hints on repeats", data.repeatHints],
  ] as const;
  return (
    <>
      <section className={panel}>
        <p className={eyebrow}>{source} · {data.role}</p>
        <h2 className="mt-1 text-lg font-bold">Personal observations</h2>
        <dl className="my-4 grid grid-cols-2 gap-4 sm:grid-cols-4">
          <Metric label="Kills counted" value={data.kills} primary />
          <Metric label="Headshots" value={data.headshots} />
          <Metric label="Deaths to AI" value={data.deaths} />
          <Metric label="Kills with hints" value={data.paired} />
        </dl>
        <p className="text-sm leading-relaxed text-silver">
          The HUD used the body to identify each family. Columns show the event sequences that accompanied
          those kills. A specialist hint alone can’t identify a species.
        </p>
        {data.families.length ? (
          <div className="mt-4 overflow-x-auto">
            <table className="w-full text-right text-xs tabular-nums sm:text-sm">
              <caption className="sr-only">Hints on counted kills by body family</caption>
              <thead className="text-text-muted">
                <tr>
                  <th className="py-2 pr-2 text-left" scope="col">Body</th>
                  {["Kills", "Grunt", "Elite", "Specialist", "No hint"].map((col) => (
                    <th key={col} scope="col" className="whitespace-nowrap pl-2">{col}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {data.families.map((row) => (
                  <tr key={row.unit} className="border-t border-border">
                    <th scope="row" className="whitespace-nowrap py-3 pr-2 text-left">{row.unit}</th>
                    <td className="pl-2 font-semibold text-gold">{row.kills}</td>
                    <td className="pl-2">{row.grunt}</td>
                    <td className="pl-2">{row.elite}</td>
                    <td className="pl-2">{row.specialist}</td>
                    <td className="pl-2">{row.none}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : <p className="mt-4 text-sm text-text-muted">No counted kills in this check. See the diagnostic counts below.</p>}
      </section>
      <section className={panel}>
        <h2 className="text-lg font-bold">HUD diagnostics</h2>
        <p className="mt-1 text-sm text-silver">
          Hints across all eligible kill events include {d.grunt} Grunt, {d.elite} Elite and {d.specialist} specialist.
          Body reads and skipped events include both kills and deaths.
        </p>
        {data.dropped > 0 && (
          <p className="mt-3 text-sm text-gold">The full HUD queue dropped {data.dropped} incidents of all kinds. This check may be incomplete.</p>
        )}
        <dl className="mt-4 grid gap-x-8 text-sm sm:grid-cols-2">
          {counters.map(([label, n]) => (
            <div key={label} className="flex items-baseline justify-between gap-3 border-t border-border py-2">
              <dt className="text-text-muted">{label}</dt>
              <dd className="font-medium tabular-nums">{n}</dd>
            </div>
          ))}
        </dl>
      </section>
    </>
  );
}
