import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { ErrorNote, Spinner } from "@mjolnir/hub-kit";
import { Check, FolderOpen, Monitor, RefreshCw, RotateCcw, SlidersHorizontal, Volume2 } from "lucide-react";
import Sections from "./Sections";
import Dialog from "./Dialog";

type Edition = "Windows" | "WinGDK" | "XboxPackage";
type Fields = Record<string, string>;
interface Config {
  edition: Edition;
  editions: Edition[];
  path: string | null;
  revision: string;
  fields: Fields;
  has_backup: boolean;
  running: boolean;
}

const source: Record<Edition, string> = {
  Windows: "Steam · Windows",
  WinGDK: "Game Pass · WinGDK",
  XboxPackage: "Game Pass · Xbox package",
};

const pages = [
  { id: "display", label: "Display", icon: Monitor },
  { id: "graphics", label: "Graphics", icon: SlidersHorizontal },
  { id: "audio", label: "Audio", icon: Volume2 },
] as const;
const groups = {
  "sg.TextureQuality": "Textures",
  "sg.ShadowQuality": "Shadows",
  "sg.ViewDistanceQuality": "View distance",
  "sg.AntiAliasingQuality": "Anti-aliasing",
  "sg.GlobalIlluminationQuality": "Global illumination",
  "sg.ReflectionQuality": "Reflections",
  "sg.PostProcessQuality": "Post-processing",
  "sg.EffectsQuality": "Effects",
  "sg.FoliageQuality": "Foliage",
  "sg.ShadingQuality": "Shading",
  "sg.LandscapeQuality": "Landscape",
};
const levels = ["Low", "Medium", "High", "Epic", "Cinematic"];
const volumes = {
  VolumeMaster: "Master volume",
  VolumeMusicMenu: "Menu music",
  VolumeSFXMenu: "Menu sound effects",
  ScreenReaderVolume: "Screen reader volume",
};

export default function GameSettings({ visible }: { visible: boolean }) {
  const [config, setConfig] = useState<Config | null>(null);
  const [draft, setDraft] = useState<Fields>({});
  const [customSize, setCustomSize] = useState(false);
  const [customLimit, setCustomLimit] = useState(false);
  const resetDraft = useCallback((fields: Fields) => {
    setDraft(fields);
    setCustomSize(false);
    setCustomLimit(false);
  }, []);
  const [page, setPage] = useState<typeof pages[number]["id"]>("display");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState("");
  const [confirm, setConfirm] = useState<"restore" | "reload" | null>(null);
  const [running, setRunning] = useState(false);
  const edited = Object.entries(draft).filter(([key, value]) => value !== config?.fields[key]);
  const dirty = edited.length > 0;
  const selected = useRef<Edition | null>(null);
  const load = useCallback(async (edition: Edition | null) => {
    setBusy(true);
    setError("");
    setSaved("");
    try {
      const result = await invoke<Config>("get_game_settings", { edition });
      setConfig(result);
      resetDraft(result.fields);
      setRunning(result.running);
      selected.current = edition;
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, [resetDraft]);

  // Keep drafts across navigation, but re-read on a new visit when clean.
  const wasVisible = useRef(false);
  useEffect(() => {
    if (visible && !wasVisible.current && !dirty && !busy) void load(selected.current);
    wasVisible.current = visible;
    if (!visible) setConfirm(null);
  }, [visible, dirty, busy, load]);

  useEffect(() => {
    if (!visible) return;
    let active = true;
    const check = () => void invoke<boolean>("game_is_running").then((value) => {
      if (active) setRunning(value);
    }).catch(() => {});
    window.addEventListener("focus", check);
    const id = running ? window.setInterval(check, 5000) : undefined;
    return () => {
      active = false;
      window.removeEventListener("focus", check);
      clearInterval(id);
    };
  }, [running, visible]);

  const commit = async (restore: boolean) => {
    if (!config || busy) return;
    setError("");
    setSaved("");
    setBusy(true);
    try {
      const args = { edition: config.edition, revision: config.revision };
      const result = restore
        ? await invoke<Config>("restore_game_settings", args)
        : await invoke<Config>("save_game_settings", { ...args, changes: Object.fromEntries(edited) });
      setConfig(result);
      resetDraft(result.fields);
      setRunning(result.running);
      setSaved(restore ? "Previous file restored" : "Saved for next launch");
    } catch (e) {
      setError(String(e));
      void invoke<boolean>("game_is_running").then(setRunning).catch(() => {});
    } finally {
      setBusy(false);
    }
  };

  if (!visible) return null;
  const change = (changes: Fields) => {
    setDraft((prev) => ({ ...prev, ...changes }));
    setSaved("");
  };
  const invalid = (customLimit && Number(draft.FrameRateLimit) < 1) || edited.some(([key, value]) => {
    const n = Number(value);
    if (key === "FrameRateLimit") {
      const unlimited = !customLimit && (value === "-1" || value === "0");
      return !unlimited && (!value || !Number.isFinite(n) || n < 1 || n > 1000);
    }
    if (key === "ResolutionSizeX" || key === "ResolutionSizeY") {
      return !/^\d+$/.test(value) || n < (key === "ResolutionSizeX" ? 640 : 360) || n > 16384;
    }
    return false;
  });
  return (
    <div className="launcher-view settings-page">
      <div className="view-top">
        <h1 className="page-title">Game settings</h1>
        <div className="flex items-center gap-2">
          {config && (
            config.editions.length > 1 ? (
              <select aria-label="Game edition" className="field" value={config.edition}
                title={dirty ? "Save or discard edits before switching editions" : "Choose which settings file to edit"}
                disabled={busy || dirty}
                onChange={(event) => void load(event.target.value as Edition)}>
                {config.editions.map((ed) => <option key={ed} value={ed}>{source[ed]}</option>)}
              </select>
            ) : <span className="text-[13px] text-text-secondary">{source[config.edition]}</span>
          )}
          {config?.path && (
            <button type="button" title={config.path} aria-label="Show settings file in Explorer" className="icon-button"
              onClick={() => void revealItemInDir(config.path!).catch((e) => setError(String(e)))}>
              <FolderOpen size={17} />
            </button>
          )}
          <button className="icon-button" disabled={busy} title="Reload settings" aria-label="Reload settings"
            onClick={() => dirty ? setConfirm("reload") : void load(selected.current)}>
            <RefreshCw size={16} className={busy ? "animate-spin" : ""} />
          </button>
        </div>
      </div>

      {!config && busy && <p className="empty"><Spinner /> Reading game settings…</p>}
      {!config?.path && error && <ErrorNote>{error}</ErrorNote>}
      {config && !config.path && !error && (
        <div className="empty">
          <Monitor size={26} />
          <h2>No settings file yet</h2>
          <p>Start Halo once with this edition, save your settings in the game, then close it and reload here.</p>
          <button className="subtle-button" disabled={busy} onClick={() => void load(selected.current)}>Reload settings</button>
        </div>
      )}
      {config?.path && (
        <>
          <Sections label="Game settings category" options={[...pages]} value={page} onSelect={setPage} />
          <fieldset disabled={busy} className="min-w-0">
            {page === "display" && (
              <Display fields={draft} change={change}
                customSize={customSize} setCustomSize={setCustomSize}
                customLimit={customLimit} setCustomLimit={setCustomLimit}
                unlimited={config.fields.FrameRateLimit === "0" ? "0" : "-1"} />
            )}
            {page === "graphics" && <Graphics fields={draft} change={change} />}
            {page === "audio" && <Audio fields={draft} change={change} />}
          </fieldset>
          <div className="save-area">
            {error && <ErrorNote>{error}</ErrorNote>}
            {running && <p className="text-mjolnir-gold text-[13px]" role="status">Close Halo before saving or restoring settings.</p>}
            {invalid && <p className="text-accent-red text-[13px]" role="alert">Use 640–16384 px for width, 360–16384 px for height and 1–1000 FPS for a custom limit.</p>}
            <div className="save-actions">
              <span role="status">
                {saved ? <><Check size={15} className="text-accent-green" />{saved}</>
                  : dirty ? `${edited.length} unsaved change${edited.length === 1 ? "" : "s"}` : "Changes apply next launch"}
              </span>
              {dirty ? (
                <button type="button" className="subtle-button" disabled={busy}
                  onClick={() => { resetDraft(config.fields); setError(""); }}>Discard</button>
              ) : config.has_backup && (
                <button className="subtle-button" onClick={() => setConfirm("restore")} disabled={running || busy}>
                  <RotateCcw size={14} /> Restore previous
                </button>
              )}
              <button className="gold-button" disabled={!dirty || busy || running || invalid} onClick={() => void commit(false)}>
                Save changes
              </button>
            </div>
          </div>
          <p className="text-xs text-text-secondary">
            Each save backs up the previous GameUserSettings.ini in the same folder.
          </p>
        </>
      )}
      {confirm && (
        <Dialog title={confirm === "restore" ? "Restore previous settings?" : "Discard unsaved changes?"}
          onClose={() => setConfirm(null)}>
          <p className="text-sm leading-relaxed text-text-secondary">{confirm === "restore"
            ? "This replaces the entire settings file, including changes made in Halo since your last save. Your current file will become the backup."
            : "Reloading the file replaces this draft with the settings saved on disk."}</p>
          <div className="mt-5 flex justify-end gap-2">
            <button className="subtle-button" onClick={() => setConfirm(null)}>Cancel</button>
            <button className="gold-button" onClick={() => {
              if (confirm === "restore") void commit(true);
              else void load(selected.current);
              setConfirm(null);
            }}>{confirm === "restore" ? "Restore settings" : "Discard and reload"}</button>
          </div>
        </Dialog>
      )}
    </div>
  );
}

interface PanelProps {
  fields: Fields;
  change: (values: Fields) => void;
}

const sizes = ["1280x720", "1366x768", "1600x900", "1920x1080", "1920x1200", "2560x1080", "2560x1440", "2560x1600", "3440x1440", "3840x2160", "5120x1440"];
const limits = ["30", "60", "90", "120", "144", "165", "240", "360"];

function Display({ fields, change, customSize, setCustomSize, customLimit, setCustomLimit, unlimited }: PanelProps & {
  customSize: boolean;
  setCustomSize: (value: boolean) => void;
  customLimit: boolean;
  setCustomLimit: (value: boolean) => void;
  unlimited: string;
}) {
  const resolution = fields.ResolutionSizeX + "x" + fields.ResolutionSizeY;
  const sizeInput = customSize || !sizes.includes(resolution);
  const limit = fields.FrameRateLimit;
  const limitInput = customLimit || (limit !== "0" && limit !== "-1" && !limits.includes(limit));
  return (
    <div className="setting-list">
      {"FullscreenMode" in fields && (
        <label className="setting-row">
          <span>Window mode</span>
          <select className="field" value={fields.FullscreenMode} onChange={(e) => change({ FullscreenMode: e.target.value })}>
            <option value="0">Fullscreen</option>
            <option value="1">Borderless fullscreen</option>
            <option value="2">Windowed</option>
          </select>
        </label>
      )}
      {"ResolutionSizeX" in fields && "ResolutionSizeY" in fields && (
        <div className="setting-row">
          <div>Resolution
            {fields.FullscreenMode === "1" && <small>Borderless mode may use your desktop resolution.</small>}
          </div>
          <div className="grid gap-2">
            <select aria-label="Resolution" className="field" value={sizeInput ? "custom" : resolution}
              onChange={(e) => {
                const next = e.target.value;
                setCustomSize(next === "custom");
                if (next === "custom") return;
                const [x,y] = next.split("x");
                change({ ResolutionSizeX: x, ResolutionSizeY: y });
              }}>
              {sizes.map((size) => <option key={size} value={size}>{size.replace("x", " × ")}</option>)}
              <option value="custom">Custom size</option>
            </select>
            {sizeInput && (
              <div className="dimensions">
                <input className="field" type="number" aria-label="Width in pixels" min={640} max={16384}
                  value={fields.ResolutionSizeX} onChange={(e) => change({ ResolutionSizeX: e.target.value })} />
                ×
                <input className="field" type="number" aria-label="Height in pixels" min={360} max={16384}
                  value={fields.ResolutionSizeY} onChange={(e) => change({ ResolutionSizeY: e.target.value })} />
              </div>
            )}
          </div>
        </div>
      )}
      {limit !== undefined && (
        <div className="setting-row">
          <span>Frame rate limit</span>
          <div className="grid gap-2">
            <select aria-label="Frame rate limit" className="field" value={limitInput ? "custom" : limit}
              onChange={(e) => {
                const next = e.target.value;
                setCustomLimit(next === "custom");
                if (next !== "custom") change({ FrameRateLimit: next });
                else if (Number(limit) <= 0) change({ FrameRateLimit: "" });
              }}>
              <option value={unlimited}>Unlimited</option>
              {limits.map((fps) => <option key={fps} value={fps}>{fps} FPS</option>)}
              <option value="custom">Custom limit</option>
            </select>
            {limitInput && (
              <input className="field" type="number" min={1} max={1000} step="any" placeholder="FPS" aria-label="Custom FPS"
                value={limit} onChange={(e) => change({ FrameRateLimit: e.target.value })} />
            )}
          </div>
        </div>
      )}
      <Toggle fields={fields} name="bUseVSync" label="VSync" change={change} />
      <Toggle fields={fields} name="bUseDynamicResolution" label="Dynamic resolution" change={change} />
    </div>
  );
}

function Toggle({ fields, change, name, label }: PanelProps & { name: string; label: string }) {
  if (!(name in fields)) return null;
  const active = fields[name] === "True";
  return (
    <div className="setting-row">
      <span>{label}</span>
      <button type="button" role="switch" className="switch" aria-label={label} aria-checked={active}
        onClick={() => change({ [name]: active ? "False" : "True" })} />
    </div>
  );
}

function Graphics({ fields, change }: PanelProps) {
  const active = Object.entries(groups).filter(([key]) => key in fields);
  if (!active.length) return <div className="setting-list" />;
  const first = fields[active[0][0]];
  const preset = active.every(([key]) => fields[key] === first) ? first : "custom";
  const options = levels.map((label, n) => <option key={n} value={n}>{label}</option>);
  return (
    <div className="setting-list">
      {active.length > 0 && (
        <>
          <label className="setting-row">
            <span>Quality preset<small>Sets all quality options below.</small></span>
            <select className="field" value={preset} aria-label="Quality preset"
              onChange={(e) => change(Object.fromEntries(active.map(([key]) => [key, e.target.value])))}>
              <option value="custom" disabled>Custom</option>
              {options}
            </select>
          </label>
          <div className="quality-grid">
            {active.map(([key, label]) => (
              <label className="setting-row" key={key}>
                {label}
                <select className="field" value={fields[key]} onChange={(e) => change({ [key]: e.target.value })}>
                  {options}
                </select>
              </label>
            ))}
          </div>
        </>
      )}
    </div>
  );
}

function Audio({ fields, change }: PanelProps) {
  return (
    <div className="setting-list">
      {Object.entries(volumes).filter(([key]) => key in fields).map(([key, label]) => {
        const volume = Math.round(Number(fields[key]) * 100);
        return (
          <label key={key} className="setting-row">
            {label}
            <span className="volume">
              <input type="range" min={0} max={100} value={volume} aria-label={label} aria-valuetext={volume + "%"}
                onChange={(e) => change({ [key]: String(Number(e.target.value) / 100) })} />
              <span>{volume}%</span>
            </span>
          </label>
        );
      })}
      <Toggle fields={fields} change={change} name="ScreenReaderEnabled" label="Screen reader" />
    </div>
  );
}
