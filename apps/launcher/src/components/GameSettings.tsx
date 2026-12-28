import { plural, t } from "../i18n";
import { type PropsWithChildren, useCallback, useEffect, useRef, useState } from "react";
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

// The settings command returns plain strings. Match the launcher's own
// validation messages exactly and preserve paths and system diagnostics.
function settingsError(message: string): string {
  switch (message) {
    case "Close Halo before saving or restoring settings.":
      return t("mods.game.close", "Close Halo before saving or restoring settings.");
    case "Halo’s settings changed on disk. Reload the file before editing again.":
      return t("mods.game.stale", "Halo’s settings changed on disk. Reload the file before editing again.");
    case "Settings changed while saving. Reload the file.":
      return t("mods.game.changed", "Settings changed while saving. Reload the file.");
    case "No launcher backup available.":
      return t("mods.game.no_backup", "No launcher backup available.");
    case "GameUserSettings.ini is read-only.":
      return t("mods.game.read_only", "GameUserSettings.ini is read-only.");
    case "Unsupported settings file encoding.":
      return t("mods.game.encoding", "Unsupported settings file encoding.");
    case "Expected a regular game settings file under 1 MiB.":
      return t("mods.game.too_large", "Expected a regular game settings file under 1 MiB.");
    case "No supported values found in GameUserSettings.ini. Save your settings in Halo first.":
      return t("mods.game.unsupported", "No supported values found in GameUserSettings.ini. Save your settings in Halo first.");
    case "Settings editor unavailable":
      return t("mods.game.unavailable", "Settings editor unavailable");
    case "Cannot locate local game data.":
      return t("mods.game.local_data", "Cannot locate local game data.");
    case "Missing config folder":
      return t("mods.game.folder", "Missing config folder");
    default:
      return message;
  }
}

export default function GameSettings({ visible }: { visible: boolean }) {
  const source: Record<Edition, string> = {
    Windows: "Steam · Windows",
    WinGDK: "Game Pass · WinGDK",
    XboxPackage: t("mods.game.xbox", "Game Pass · Xbox package"),
  };

  const pages = [
    { id: "display", label: t("mods.game.display", "Display"), icon: Monitor },
    { id: "graphics", label: t("mods.game.graphics", "Graphics"), icon: SlidersHorizontal },
    { id: "audio", label: t("mods.game.audio", "Audio"), icon: Volume2 },
  ] as const;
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
  const [saved, setSaved] = useState<"" | "restored" | "saved">("");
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
      setSaved(restore ? "restored" : "saved");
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
        <h1 className="page-title">{t("mods.game.title", "Game settings")}</h1>
        <div className="flex items-center gap-2">
          {config && (
            config.editions.length > 1 ? (
              <select aria-label={t("mods.game.edition", "Game edition")} className="field" value={config.edition}
                title={dirty ? t("mods.game.need_save", "Save or discard edits before switching editions") : t("mods.game.choose_file", "Choose which settings file to edit")}
                disabled={busy || dirty}
                onChange={(event) => void load(event.target.value as Edition)}>
                {config.editions.map((ed) => <option key={ed} value={ed}>{source[ed]}</option>)}
              </select>
            ) : <span className="text-[13px] text-text-secondary">{source[config.edition]}</span>
          )}
          {config?.path && (
            <button type="button" title={config.path} aria-label={t("mods.game.explorer", "Show settings file in Explorer")} className="icon-button"
              onClick={() => void revealItemInDir(config.path!).catch((e) => setError(String(e)))}>
              <FolderOpen size={17} />
            </button>
          )}
          <button className="icon-button" disabled={busy} title={t("mods.game.reload", "Reload settings")} aria-label={t("mods.game.reload", "Reload settings")}
            onClick={() => dirty ? setConfirm("reload") : void load(selected.current)}>
            <RefreshCw size={16} className={busy ? "animate-spin" : ""} />
          </button>
        </div>
      </div>

      {!config && busy && <p className="empty"><Spinner /> {t("mods.game.reading", "Reading game settings…")}</p>}
      {!config?.path && error && <ErrorNote>{settingsError(error)}</ErrorNote>}
      {config && !config.path && !error && (
        <div className="empty">
          <Monitor size={26} />
          <h2>{t("mods.game.no_file", "No settings file yet")}</h2>
          <p>{t("mods.game.start", "Start Halo once with this edition, save your settings in the game, then close it and reload here.")}</p>
          <button className="subtle-button" disabled={busy} onClick={() => void load(selected.current)}>{t("mods.game.reload", "Reload settings")}</button>
        </div>
      )}
      {config?.path && (
        <>
          <Sections label={t("mods.game.category", "Game settings category")} options={[...pages]} value={page} onSelect={setPage} />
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
            {error && <ErrorNote>{settingsError(error)}</ErrorNote>}
            {running && <p className="text-mjolnir-gold text-[13px]" role="status">{t("mods.game.close", "Close Halo before saving or restoring settings.")}</p>}
            {invalid && <p className="text-accent-red text-[13px]" role="alert">{t("mods.game.invalid", "Use 640–16384 px for width, 360–16384 px for height and 1–1000 FPS for a custom limit.")}</p>}
            <div className="save-actions flex-wrap">
              <span role="status">
                {saved ? <><Check size={15} className="text-accent-green" />
                  {saved === "restored" ? t("mods.game.restored", "Previous file restored")
                    : t("mods.game.saved", "Saved for next launch")}</>
                  : dirty ? plural("mods.game.unsaved", edited.length, "{count} unsaved change", "{count} unsaved changes") : t("mods.game.apply", "Changes apply next launch")}
              </span>
              {dirty ? (
                <button type="button" className="subtle-button" disabled={busy}
                  onClick={() => { resetDraft(config.fields); setError(""); }}>{t("mods.game.discard", "Discard")}</button>
              ) : config.has_backup && (
                <button className="subtle-button" onClick={() => setConfirm("restore")} disabled={running || busy}>
                  <RotateCcw size={14} /> {t("mods.game.restore", "Restore previous")}
                </button>
              )}
              <button className="gold-button" disabled={!dirty || busy || running || invalid} onClick={() => void commit(false)}>
                {t("mods.game.save", "Save changes")}
              </button>
            </div>
          </div>
          <p className="text-xs text-text-secondary">
            {t("mods.game.backup", "Each save backs up the previous GameUserSettings.ini in the same folder.")}
          </p>
        </>
      )}
      {confirm && (
        <Dialog title={confirm === "restore" ? t("mods.game.restore_title", "Restore previous settings?") : t("mods.game.discard_title", "Discard unsaved changes?")}
          onClose={() => setConfirm(null)}>
          <p className="text-sm leading-relaxed text-text-secondary">{confirm === "restore"
            ? t("mods.game.restore_detail", "This replaces the entire settings file, including changes made in Halo since your last save. Your current file will become the backup.")
            : t("mods.game.reload_detail", "Reloading the file replaces this draft with the settings saved on disk.")}</p>
          <div className="mt-5 flex flex-wrap justify-end gap-2">
            <button className="subtle-button" onClick={() => setConfirm(null)}>{t("mods.cancel", "Cancel")}</button>
            <button className="gold-button" onClick={() => {
              if (confirm === "restore") void commit(true);
              else void load(selected.current);
              setConfirm(null);
            }}>{confirm === "restore" ? t("mods.game.restore_confirm", "Restore settings") : t("mods.game.discard_confirm", "Discard and reload")}</button>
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

function SettingList({ children }: PropsWithChildren) {
  return (
    <div className="setting-list">
      {children}
      <p className="setting-list-empty">
        {t("mods.game.empty", "No supported settings in this section. Save your options in Halo and reload the file.")}
      </p>
    </div>
  );
}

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
    <SettingList>
      {"FullscreenMode" in fields && (
        <label className="setting-row">
          <span>{t("mods.game.window_mode", "Window mode")}</span>
          <select className="field" value={fields.FullscreenMode} onChange={(e) => change({ FullscreenMode: e.target.value })}>
            <option value="0">{t("mods.game.fullscreen", "Fullscreen")}</option>
            <option value="1">{t("mods.game.borderless", "Borderless fullscreen")}</option>
            <option value="2">{t("mods.game.windowed", "Windowed")}</option>
          </select>
        </label>
      )}
      {"ResolutionSizeX" in fields && "ResolutionSizeY" in fields && (
        <div className="setting-row">
          <div>{t("mods.game.resolution", "Resolution")}
            {fields.FullscreenMode === "1" && <small>{t("mods.game.desktop", "Borderless mode may use your desktop resolution.")}</small>}
          </div>
          <div className="grid gap-2">
            <select aria-label={t("mods.game.resolution", "Resolution")} className="field" value={sizeInput ? "custom" : resolution}
              onChange={(e) => {
                const next = e.target.value;
                setCustomSize(next === "custom");
                if (next === "custom") return;
                const [x,y] = next.split("x");
                change({ ResolutionSizeX: x, ResolutionSizeY: y });
              }}>
              {sizes.map((size) => <option key={size} value={size}>{size.replace("x", " × ")}</option>)}
              <option value="custom">{t("mods.game.custom_size", "Custom size")}</option>
            </select>
            {sizeInput && (
              <div className="dimensions">
                <input className="field" type="number" aria-label={t("mods.game.width", "Width in pixels")} min={640} max={16384}
                  value={fields.ResolutionSizeX} onChange={(e) => change({ ResolutionSizeX: e.target.value })} />
                ×
                <input className="field" type="number" aria-label={t("mods.game.height", "Height in pixels")} min={360} max={16384}
                  value={fields.ResolutionSizeY} onChange={(e) => change({ ResolutionSizeY: e.target.value })} />
              </div>
            )}
          </div>
        </div>
      )}
      {limit !== undefined && (
        <div className="setting-row">
          <span>{t("mods.game.frame_rate", "Frame rate limit")}</span>
          <div className="grid gap-2">
            <select aria-label={t("mods.game.frame_rate", "Frame rate limit")} className="field" value={limitInput ? "custom" : limit}
              onChange={(e) => {
                const next = e.target.value;
                setCustomLimit(next === "custom");
                if (next !== "custom") change({ FrameRateLimit: next });
                else if (Number(limit) <= 0) change({ FrameRateLimit: "" });
              }}>
              <option value={unlimited}>{t("mods.game.unlimited", "Unlimited")}</option>
              {limits.map((fps) => <option key={fps} value={fps}>{t("mods.game.rate", "{fps} FPS", { fps })}</option>)}
              <option value="custom">{t("mods.game.custom_limit", "Custom limit")}</option>
            </select>
            {limitInput && (
              <input className="field" type="number" min={1} max={1000} step="any" placeholder={t("mods.game.fps_unit", "FPS")} aria-label={t("mods.game.fps", "Custom FPS")}
                value={limit} onChange={(e) => change({ FrameRateLimit: e.target.value })} />
            )}
          </div>
        </div>
      )}
      <Toggle fields={fields} name="bUseVSync" label={t("mods.game.vsync", "VSync")} change={change} />
      <Toggle fields={fields} name="bUseDynamicResolution" label={t("mods.game.dynamic", "Dynamic resolution")} change={change} />
    </SettingList>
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
  const groups = {
    "sg.TextureQuality": t("mods.game.textures", "Textures"),
    "sg.ShadowQuality": t("mods.game.shadows", "Shadows"),
    "sg.ViewDistanceQuality": t("mods.game.view_distance", "View distance"),
    "sg.AntiAliasingQuality": t("mods.game.antialiasing", "Anti-aliasing"),
    "sg.GlobalIlluminationQuality": t("mods.game.illumination", "Global illumination"),
    "sg.ReflectionQuality": t("mods.game.reflections", "Reflections"),
    "sg.PostProcessQuality": t("mods.game.post", "Post-processing"),
    "sg.EffectsQuality": t("mods.game.effects", "Effects"),
    "sg.FoliageQuality": t("mods.game.foliage", "Foliage"),
    "sg.ShadingQuality": t("mods.game.shading", "Shading"),
    "sg.LandscapeQuality": t("mods.game.landscape", "Landscape"),
  };
  const levels = [
    t("mods.game.low", "Low"),
    t("mods.game.medium", "Medium"),
    t("mods.game.high", "High"),
    t("mods.game.epic", "Epic"),
    t("mods.game.cinematic", "Cinematic"),
  ];
  const active = Object.entries(groups).filter(([key]) => key in fields);
  if (!active.length) return <SettingList />;
  const first = fields[active[0][0]];
  const preset = active.every(([key]) => fields[key] === first) ? first : "custom";
  const options = levels.map((label, n) => <option key={n} value={n}>{label}</option>);
  return (
    <SettingList>
      {active.length > 0 && (
        <>
          <label className="setting-row">
            <span>{t("mods.game.quality", "Quality preset")}<small>{t("mods.game.quality_note", "Sets all quality options below.")}</small></span>
            <select className="field" value={preset} aria-label={t("mods.game.quality", "Quality preset")}
              onChange={(e) => change(Object.fromEntries(active.map(([key]) => [key, e.target.value])))}>
              <option value="custom" disabled>{t("mods.game.custom", "Custom")}</option>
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
    </SettingList>
  );
}

function Audio({ fields, change }: PanelProps) {
  const volumes = {
    VolumeMaster: t("mods.game.volume", "Master volume"),
    VolumeMusicMenu: t("mods.game.music", "Menu music"),
    VolumeSFXMenu: t("mods.game.sounds", "Menu sound effects"),
    ScreenReaderVolume: t("mods.game.reader_volume", "Screen reader volume"),
  };
  return (
    <SettingList>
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
      <Toggle fields={fields} change={change} name="ScreenReaderEnabled" label={t("mods.game.reader", "Screen reader")} />
    </SettingList>
  );
}
