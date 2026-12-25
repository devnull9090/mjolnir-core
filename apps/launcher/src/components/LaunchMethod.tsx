import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ErrorNote } from "@mjolnir/hub-kit";

type Method = "steam" | "gamepass" | "exe";

/** Rust's view of the copies on this PC and what the next launch does. */
interface LaunchOptions {
  steam: string | null;
  gamepass: string | null;
  active: Method | null;
  custom_exe: string | null;
  folder_set: boolean;
  modded: boolean;
  problem: string | null;
}

const stores = [
  { value: "steam", name: "Steam" },
  { value: "gamepass", name: "Game Pass (Xbox app)" },
] as const;

/** What Launch Game will do with the chosen copy, in the player's terms. */
function outcome(options: LaunchOptions): string {
  if (options.active === "exe") {
    return "Launch Game starts your EXE with Easy Anti-Cheat off (-noeac). To go back, choose a store above.";
  }
  const copies = options.steam && options.gamepass ? " Each copy has its own mods folder." : "";
  return (options.modded
    ? "Launch Game starts this copy with Easy Anti-Cheat off (-noeac), so your mods and MJOLNIR lobbies work. For Firefight and other protected modes, set aside your mods in Home’s play options."
    : "No mods are in this copy’s folder, so Launch Game starts it through the store as usual.") + copies;
}

/** Which copy of the game Launch Game starts. Whether Easy Anti-Cheat runs is
 * not a choice here: it follows from the mods in that copy's folder. */
export default function LaunchMethod({ shown, onInstallation, onChanged }: {
  shown: boolean;
  onInstallation: () => void;
  onChanged: () => void;
}) {
  const [options, setOptions] = useState<LaunchOptions | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  // Read again on each visit: the folder can change under Installation.
  useEffect(() => {
    if (!shown) return;
    let live = true;
    invoke<LaunchOptions>("get_launch_options")
      .then((next) => { if (live) { setOptions(next); setError(""); } })
      .catch((e) => { if (live) setError(String(e)); });
    return () => { live = false; };
  }, [shown]);

  const choose = async (method: Method, exe: string | null = null) => {
    setBusy(true);
    setError("");
    try {
      setOptions(await invoke<LaunchOptions>("set_launch_method", { method, exe }));
      onChanged();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const browse = async () => {
    try {
      const exe = await open({ multiple: false, filters: [{ name: "Executable", extensions: ["exe"] }] });
      if (typeof exe === "string") await choose("exe", exe);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="mb-4 space-y-3">
      {error && <ErrorNote>{error}</ErrorNote>}
      {options?.problem && (
        <ErrorNote>
          {options.problem}{" "}
          <button onClick={onInstallation} className="underline">Choose game folder</button>
        </ErrorNote>
      )}
      {stores.map((store) => {
        const path = options?.[store.value];
        const selected = options?.active === store.value;
        return (
          <label key={store.value}
            className={`flex items-start gap-3 rounded-xl border p-4 transition-colors ${
              selected ? "border-mjolnir-gold/50 bg-surface-card" : "border-border-subtle bg-surface-secondary"
            } ${path ? "cursor-pointer hover:border-text-secondary/50" : "opacity-60"}`}
          >
            <input type="radio" name="launch_method" value={store.value} checked={selected}
              disabled={busy || !path} onChange={() => void choose(store.value)}
              className="mt-1 accent-mjolnir-gold" />
            <div className="min-w-0">
              <span className="text-sm font-medium">{store.name}</span>
              <p className="mt-0.5 break-all text-xs leading-relaxed text-text-secondary">
                {!options ? "Looking for the game…"
                  : path ?? (options.folder_set ? "Not used: the game folder is set in Installation" : "Not found on this PC")}
              </p>
            </div>
          </label>
        );
      })}
      {options?.active && !options.problem && (
        <p className="text-xs leading-relaxed text-text-secondary">{outcome(options)}</p>
      )}
      <details open={options?.active === "exe" || undefined} className="text-xs text-text-secondary">
        <summary className="cursor-pointer">Use a specific EXE</summary>
        <div className="mt-2 flex items-center gap-3">
          <span className="min-w-0 flex-1 select-text break-all">
            {options?.custom_exe ?? "Only for a copy the launcher cannot find. It always starts with Easy Anti-Cheat off."}
          </span>
          <button onClick={() => void browse()} disabled={busy || !options} className="subtle-button shrink-0">Browse…</button>
        </div>
      </details>
    </div>
  );
}
