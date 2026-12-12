import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { api, type MegaloDocument, type MegaloTemplateInfo } from "../lib/api";

/**
 * Megalo gametype studio (`blam-megalo`): inspect existing `.mglo` / MCC Reach BLF
 * variants, instantiate classic templates (Slayer, CTF, KotH, Oddball, Juggernaut,
 * Race, Rally), tweak base options, and save round-trip-validated `.mglo` bitstreams.
 */
export function MegaloViewer() {
  const [templates, setTemplates] = useState<MegaloTemplateInfo[]>([]);
  const [selectedTpl, setSelectedTpl] = useState("slayer");
  const [doc, setDoc] = useState<MegaloDocument | null>(null);
  const [sourcePath, setSourcePath] = useState<string | null>(null);

  const [name, setName] = useState("Custom Slayer");
  const [description, setDescription] = useState("Megalo CU4 game variant");
  const [scoreToWin, setScoreToWin] = useState(25);
  const [roundTimeMinutes, setRoundTimeMinutes] = useState(12);
  const [rounds, setRounds] = useState(1);
  const [teamsEnabled, setTeamsEnabled] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [showDump, setShowDump] = useState(false);

  useEffect(() => {
    void api.megaloListTemplates().then((list) => {
      setTemplates(list);
      if (list.length > 0) void loadTemplate(list[0].id);
    });
  }, []);

  function syncFromDoc(d: MegaloDocument) {
    setDoc(d);
    setName(d.name);
    setDescription(d.description);
    setScoreToWin(d.score_to_win);
    setRoundTimeMinutes(d.round_time_minutes);
    setRounds(Math.max(1, d.rounds));
    setTeamsEnabled(d.teams_enabled);
  }

  async function loadTemplate(id: string) {
    setSelectedTpl(id);
    setSourcePath(null);
    setError(null);
    setStatus(null);
    try {
      const d = await api.megaloCreateTemplate(id);
      syncFromDoc(d);
    } catch (e) {
      setError(String(e));
    }
  }

  async function onOpenFile() {
    const picked = await openDialog({
      title: "Open Megalo .mglo or BLF .bin/.mvar variant",
      filters: [{ name: "Megalo / BLF Variant", extensions: ["mglo", "bin", "mvar"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    setError(null);
    setStatus(null);
    try {
      const d = await api.megaloOpen(picked);
      setSourcePath(picked);
      syncFromDoc(d);
      setStatus(`Loaded ${picked.split(/[\\/]/).pop()}`);
    } catch (e) {
      setError(String(e));
    }
  }

  async function onSave() {
    const dest = await save({
      defaultPath: `${selectedTpl || "custom"}.mglo`,
      filters: [{ name: "Megalo variant", extensions: ["mglo"] }],
    });
    if (!dest) return;
    setError(null);
    setStatus(null);
    try {
      const saved = await api.megaloSave({
        dest,
        templateId: selectedTpl,
        sourcePath,
        name,
        description,
        scoreToWin: Number(scoreToWin) || 0,
        roundTimeMinutes: Math.max(0, Math.min(255, Number(roundTimeMinutes) || 0)),
        rounds: Math.max(1, Math.min(31, Number(rounds) || 1)),
        teamsEnabled,
      });
      syncFromDoc(saved);
      setSourcePath(dest);
      setStatus(`Saved & validated bitstream to ${dest}`);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-border-subtle px-6 py-3">
        <span className="font-mono text-[10px] uppercase tracking-wider text-accent-green">
          megalo rules
        </span>
        <select
          value={selectedTpl}
          onChange={(e) => void loadTemplate(e.target.value)}
          className="border border-border-subtle bg-surface-card px-2 py-1 font-mono text-xs text-text-primary outline-none focus:border-mjolnir-gold"
        >
          {templates.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name} — {t.description}
            </option>
          ))}
        </select>
        <button
          type="button"
          onClick={() => void onOpenFile()}
          className="border border-border-subtle px-2.5 py-1 font-mono text-xs text-text-secondary hover:bg-surface-hover"
        >
          open .mglo / .bin…
        </button>
        <button
          type="button"
          onClick={() => void onSave()}
          className="border border-mjolnir-gold/60 bg-mjolnir-gold/10 px-2.5 py-1 font-mono text-xs text-mjolnir-gold hover:bg-mjolnir-gold/20"
        >
          validate &amp; save .mglo…
        </button>
        {doc?.dump && (
          <button
            type="button"
            onClick={() => setShowDump((v) => !v)}
            className="ml-auto border border-border-subtle px-2 py-1 font-mono text-[11px] text-text-dim hover:bg-surface-hover"
          >
            {showDump ? "hide grammar dump" : "show grammar dump"}
          </button>
        )}
      </div>

      {status && (
        <div className="border-b border-border-subtle bg-accent-green/5 px-6 py-2 font-mono text-xs text-accent-green">
          {status}
        </div>
      )}
      {error && (
        <div className="border-b border-border-subtle bg-accent-red/5 px-6 py-2 font-mono text-xs text-accent-red">
          {error}
        </div>
      )}

      {doc && (
        <div className="grid min-h-0 flex-1 grid-cols-1 gap-6 overflow-y-auto p-6 lg:grid-cols-2">
          <div className="flex flex-col gap-3">
            <h3 className="font-mono text-xs uppercase tracking-wider text-mjolnir-gold">
              Variant Options
            </h3>
            <label className="flex flex-col gap-1 font-mono text-xs">
              <span className="text-[10px] uppercase text-text-dim">Label</span>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                className="border border-border-subtle bg-surface-card px-2 py-1.5 text-text-primary outline-none focus:border-mjolnir-gold"
              />
            </label>
            <div className="grid grid-cols-3 gap-2 font-mono text-xs">
              <label className="flex flex-col gap-1">
                <span className="text-[10px] uppercase text-text-dim">Score to Win</span>
                <input
                  type="number"
                  value={scoreToWin}
                  onChange={(e) => setScoreToWin(Number(e.target.value))}
                  className="border border-border-subtle bg-surface-card px-2 py-1.5 text-text-primary outline-none focus:border-mjolnir-gold"
                />
              </label>
              <label className="flex flex-col gap-1">
                <span className="text-[10px] uppercase text-text-dim">Time Limit (min)</span>
                <input
                  type="number"
                  min={0}
                  max={255}
                  value={roundTimeMinutes}
                  onChange={(e) => setRoundTimeMinutes(Number(e.target.value))}
                  className="border border-border-subtle bg-surface-card px-2 py-1.5 text-text-primary outline-none focus:border-mjolnir-gold"
                />
              </label>
              <label className="flex flex-col gap-1">
                <span className="text-[10px] uppercase text-text-dim">Rounds (1-31)</span>
                <input
                  type="number"
                  min={1}
                  max={31}
                  value={rounds}
                  onChange={(e) => setRounds(Number(e.target.value))}
                  className="border border-border-subtle bg-surface-card px-2 py-1.5 text-text-primary outline-none focus:border-mjolnir-gold"
                />
              </label>
            </div>
            <label className="flex items-center gap-2 font-mono text-xs text-text-secondary">
              <input
                type="checkbox"
                checked={teamsEnabled}
                onChange={(e) => setTeamsEnabled(e.target.checked)}
                className="accent-mjolnir-gold"
              />
              Teams Enabled
            </label>
            <div className="border border-border-subtle bg-surface-secondary/50 p-3 font-mono text-[11px] text-text-secondary">
              <p>{doc.raw_summary}</p>
              <p className="mt-1 text-text-dim">
                roundtrip check:{" "}
                <span className={doc.valid_roundtrip ? "text-accent-green" : "text-accent-red"}>
                  {doc.valid_roundtrip ? "VALID" : "INVALID"}
                </span>{" "}
                · respawn {doc.respawn_seconds}s
              </p>
              {doc.strings.length > 0 && (
                <p className="mt-1 text-text-dim">strings: {doc.strings.join(", ")}</p>
              )}
            </div>
          </div>

          <div className="flex min-h-0 flex-col gap-2">
            <h3 className="font-mono text-xs uppercase tracking-wider text-mjolnir-gold">
              Script Triggers ({doc.triggers.length})
            </h3>
            <div className="min-h-64 flex-1 overflow-y-auto border border-border-subtle bg-surface-secondary/40 p-3 font-mono text-[11px] text-text-secondary">
              {showDump && doc.dump ? (
                <pre className="whitespace-pre-wrap text-[10px] text-text-dim">{doc.dump}</pre>
              ) : doc.triggers.length === 0 ? (
                <span className="text-text-dim">No triggers listed.</span>
              ) : (
                <ul className="space-y-1">
                  {doc.triggers.map((t, i) => (
                    <li key={i} className="border-b border-border-subtle/40 pb-1">
                      {t}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
