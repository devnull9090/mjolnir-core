import { SectionHeading, TEAM_TEXT, TableFrame } from "../../components/ui";
import type { LiveMatch } from "@/lib/api/lobby";
import { duration } from "../../matches/_components/format";

type Row = LiveMatch["players"][number];

/** As the in-game scoreboard sorts (MJOLNIRHud scoreboard.lua `Board.rows`). */
const standing = (a: Row, b: Row) => b.score - a.score || b.kills - a.kills || a.deaths - b.deaths;

/**
 * The match under way, as of the host's last heartbeat. Names are the game's
 * own and nothing vouches for them until the match is reported, so they link
 * to nobody.
 */
export function LiveScoreboard({ live }: { live: LiveMatch }) {
  const { team_scores: teams, players } = live;
  const groups: { team: "red" | "blue" | null; rows: Row[] }[] = teams
    ? ([...(["red", "blue"] as const), null] as const)
        .map((team) => ({ team, rows: players.filter((p) => p.team === team).sort(standing) }))
        .filter((g) => g.team !== null || g.rows.length > 0)
    : [{ team: null, rows: [...players].sort(standing) }];

  return (
    <section aria-labelledby="scoreboard" className="mt-10">
      <SectionHeading
        id="scoreboard"
        aside={<span className="text-text-muted tabular-nums">{duration(live.elapsed_s * 1000)} played</span>}
      >
        Scoreboard
      </SectionHeading>
      <TableFrame>
        <table className="w-full text-sm">
          <thead className="bg-surface-raised text-xs uppercase tracking-wide text-text-muted">
            <tr>
              <th scope="col" className="px-4 py-3 text-left">Player</th>
              <th scope="col" className="px-2 py-3 text-right sm:px-3">Score</th>
              {["Kills", "Assists", "Deaths"].map((label) => (
                <th key={label} scope="col" aria-label={label} className="px-2 py-3 text-right last:pr-4 sm:px-3">
                  {label[0]}
                  <span className="hidden sm:inline">{label.slice(1)}</span>
                </th>
              ))}
            </tr>
          </thead>
          {groups.map(({ team, rows }) => (
            <tbody key={team ?? "all"}>
              {teams && (
                <tr className="border-t border-border bg-surface-raised/60">
                  <th scope="rowgroup" className={`px-4 py-2.5 text-left font-bold ${team ? TEAM_TEXT[team] : "text-text-muted"}`}>
                    {team ? `${team === "red" ? "Red" : "Blue"} team` : "No team yet"}
                  </th>
                  <td className={`px-2 py-2.5 text-right text-base font-bold tabular-nums sm:px-3 ${team ? TEAM_TEXT[team] : ""}`}>
                    {team && teams[team]}
                  </td>
                  <td colSpan={3} />
                </tr>
              )}
              {rows.map((p, i) => (
                <tr key={i} className="border-t border-border tabular-nums">
                  <td className="max-w-40 truncate px-4 py-3 font-semibold text-foreground sm:max-w-80" title={p.name}>
                    {p.name}
                  </td>
                  <td className="px-2 py-3 text-right font-semibold text-foreground sm:px-3">{p.score}</td>
                  <td className="px-2 py-3 text-right text-text-muted sm:px-3">{p.kills}</td>
                  <td className="px-2 py-3 text-right text-text-muted sm:px-3">{p.assists}</td>
                  <td className="py-3 pl-2 pr-4 text-right text-text-muted sm:pl-3">{p.deaths}</td>
                </tr>
              ))}
            </tbody>
          ))}
        </table>
      </TableFrame>
    </section>
  );
}
