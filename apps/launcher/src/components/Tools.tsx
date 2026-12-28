import { getLocale, knownText, t } from "../i18n";
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ActionButton, ErrorNote, RefreshIcon, Spinner } from "@mjolnir/hub-kit";

interface ToolStatus {
  id: string;
  name: string;
  description: string;
  installed_version: string | null;
  latest_version: string | null;
  update_available: boolean;
  size: number;
  /** Why the latest version is unknown, when it is. */
  error: string | null;
}

interface ToolProgress {
  id: string;
  stage: string;
  message: string;
  percent: number;
}

function megabytes(mb: number): string {
  return mb.toLocaleString(getLocale(), { minimumFractionDigits: 1, maximumFractionDigits: 1, useGrouping: false }) + " MB";
}

// Keep the event and source fields intact. Resolve tools.rs messages as the
// screen renders, including an in-flight transfer when the language changes.
function toolProgress({ stage, message }: ToolProgress): string {
  switch (stage) {
    case "downloading": {
      if (message === "Checking for the latest build...") {
        return t("updates.tool_checking", "Checking for the latest build...");
      }
      const sizes = message.match(/^Downloading\.\.\. (\d+\.\d) MB \/ (\d+\.\d) MB$/);
      if (sizes) {
        return t("updates.tool_downloading", "Downloading... {current} / {total}", {
          current: megabytes(Number(sizes[1])), total: megabytes(Number(sizes[2])),
        });
      }
      return knownText(message, "updates.download_active", "Downloading...");
    }
    case "verifying": return knownText(message, "updates.tool_verify", "Verifying download...");
    case "installing": return knownText(message, "updates.tool_installing", "Installing...");
    case "done":
      if (message.startsWith("Installed v")) {
        return t("updates.tool_done", "Installed v{version}", { version: message.slice("Installed v".length) });
      }
  }
  return message;
}

export function toolError(message: string): string {
  if (message === "That tool is not installed.") return t("updates.tool_missing", "That tool is not installed.");
  const checksum = message.match(/^Download did not match the published checksum \(expected ([\da-f]+), got ([\da-f]+)\)$/i);
  if (checksum) {
    return t("updates.tool_checksum", "Download did not match the published checksum (expected {expected}, got {actual})", {
      expected: checksum[1], actual: checksum[2],
    });
  }
  const separator = message.indexOf(": ");
  if (separator !== -1) {
    const reason = message.slice(separator + 2);
    switch (message.slice(0, separator)) {
      case "Unknown tool": return t("updates.tool_unknown", "Unknown tool: {reason}", { reason });
      case "HTTP client error": return t("updates.tool_client", "HTTP client error: {reason}", { reason });
      case "Could not reach the release server": return t("updates.tool_server", "Could not reach the release server: {reason}", { reason });
      case "Could not read the tool manifest": return t("updates.tool_manifest", "Could not read the tool manifest: {reason}", { reason });
      case "Download failed": return t("updates.tool_download", "Download failed: {reason}", { reason });
      case "Download read error": return t("updates.tool_read", "Download read error: {reason}", { reason });
      case "Could not record the install": return t("updates.tool_record", "Could not record the install: {reason}", { reason });
    }
  }
  const response = message.match(/^(Release server returned|Download failed with status) (\d{3}.*)$/);
  if (response) {
    const status = response[2];
    return response[1] === "Release server returned"
      ? t("updates.tool_response", "Release server returned {status}", { status })
      : t("updates.tool_status", "Download failed with status {status}", { status });
  }
  // The path and OS error remain verbatim for troubleshooting.
  const file = message.match(/^Could not (create|write|place|start|remove) (.+: .+)$/);
  if (!file) return message;
  const detail = file[2];
  switch (file[1]) {
    case "create": return t("updates.tool_create", "Could not create {detail}", { detail });
    case "write": return t("updates.tool_write", "Could not write {detail}", { detail });
    case "place": return t("updates.tool_place", "Could not place {detail}", { detail });
    case "start": return t("updates.tool_start", "Could not start {detail}", { detail });
    case "remove": return t("updates.tool_remove", "Could not remove {detail}", { detail });
    default: return message;
  }
}

export default function Tools() {
  const [tools, setTools] = useState<ToolStatus[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [progress, setProgress] = useState<Record<string, ToolProgress>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setTools(await invoke<ToolStatus[]>("get_tools"));
      setLoadError(null);
    } catch (e) {
      console.error(e);
      setLoadError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const stop = listen<ToolProgress>("tool-progress", (event) => {
      setProgress((p) => ({ ...p, [event.payload.id]: event.payload }));
    });
    return () => {
      void stop.then((unlisten) => unlisten());
    };
  }, []);

  async function install(id: string) {
    setErrors((e) => ({ ...e, [id]: "" }));
    try {
      await invoke("install_tool", { id });
      await refresh();
    } catch (e) {
      setErrors((prev) => ({ ...prev, [id]: String(e) }));
    } finally {
      setProgress((p) => {
        const next = { ...p };
        delete next[id];
        return next;
      });
    }
  }

  async function launch(id: string) {
    setErrors((e) => ({ ...e, [id]: "" }));
    try {
      await invoke("launch_tool", { id });
    } catch (e) {
      setErrors((prev) => ({ ...prev, [id]: String(e) }));
    }
  }

  async function uninstall(id: string) {
    try {
      await invoke("uninstall_tool", { id });
      await refresh();
    } catch (e) {
      setErrors((prev) => ({ ...prev, [id]: String(e) }));
    }
  }

  if (loading && tools.length === 0) {
    return (
      <div className="max-w-5xl mx-auto flex items-center gap-2 text-sm text-text-secondary">
        <Spinner className="w-4 h-4" /> {t("updates.tools_check", "Checking for tools…")}
      </div>
    );
  }

  return (
    <div className="collection-page">
      <div className="view-top">
        <h1 className="page-title">{t("updates.tools", "Tools")}</h1>
        <ActionButton
          tone="neutral"
          size="sm"
          onClick={() => void refresh()}
          disabled={loading}
        >
          <RefreshIcon className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
          {t("updates.refresh", "Refresh")}
        </ActionButton>
      </div>

      {loadError && (
        <ErrorNote>{t("updates.tools_error", "Could not load companion tools ({reason}).", { reason: toolError(loadError) })}</ErrorNote>
      )}

      {!loadError && tools.length === 0 && (
        <div className="rounded-xl border border-dashed border-border-subtle bg-surface-secondary/50 p-6 text-center text-sm text-text-secondary">
          {t("updates.tools_empty", "No companion tools are available right now.")}
        </div>
      )}

      {tools.map((tool) => {
        const busy = progress[tool.id];
        const installed = tool.installed_version !== null;
        return (
          <div
            key={tool.id}
            className="launcher-card bg-surface-secondary border border-border-subtle rounded-xl p-5 hover:border-mjolnir-gold/40"
          >
            <div className="flex flex-wrap items-start gap-4">
              <div className="flex-1 min-w-0 basis-64 break-words">
                <div className="flex items-center gap-2 flex-wrap">
                  <h3 className="font-semibold">{tool.name}</h3>
                  {installed && (
                    <span className="text-[11px] px-1.5 py-0.5 rounded bg-surface-hover text-text-secondary">
                      v{tool.installed_version}
                    </span>
                  )}
                  {tool.update_available && (
                    <span className="text-[11px] px-1.5 py-0.5 rounded bg-mjolnir-gold/15 text-mjolnir-gold">
                      {t("updates.tools_available", "v{version} available", { version: tool.latest_version ?? "" })}
                    </span>
                  )}
                </div>
                <p className="text-sm text-text-secondary mt-1">
                  {tool.id === "tag-editor"
                    ? knownText(tool.description, "updates.tag_editor", "Browse and edit the Blam tags and textures inside your installed game.")
                    : tool.description}
                </p>

                {!installed && tool.latest_version && (
                  <p className="text-xs text-text-secondary mt-1">
                    v{tool.latest_version}
                    {tool.size ? ` · ${megabytes(tool.size / 1_048_576)}` : ""}
                  </p>
                )}
                {tool.error && (
                  <p className="text-xs text-amber-400/80 mt-1">
                    {t("updates.tools_failed", "Could not check for updates: {reason}", { reason: toolError(tool.error) })}
                  </p>
                )}
                {errors[tool.id] && (
                  <p className="text-xs text-red-400 mt-1">{toolError(errors[tool.id])}</p>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {installed && (
                  <button
                    onClick={() => void launch(tool.id)}
                    disabled={!!busy}
                    className="px-3 py-2 rounded-lg text-sm font-semibold
                      bg-gradient-to-r from-mjolnir-gold to-mjolnir-gold-dim text-surface-primary
                      hover:brightness-110 disabled:opacity-50 cursor-pointer transition-all"
                  >
                    {t("updates.tool_open", "Open")}
                  </button>
                )}
                {(!installed || tool.update_available) && (
                  <button
                    onClick={() => void install(tool.id)}
                    disabled={!!busy || !tool.latest_version}
                    className="px-3 py-2 rounded-lg text-sm font-medium
                      border border-mjolnir-gold/40 text-mjolnir-gold
                      hover:bg-mjolnir-gold/10 disabled:opacity-40 cursor-pointer transition-all"
                  >
                    {busy ? t("updates.tool_working", "Working…")
                      : installed ? t("updates.update", "Update")
                      : t("updates.install", "Install")}
                  </button>
                )}
                {installed && !busy && (
                  <button
                    onClick={() => void uninstall(tool.id)}
                    className="px-2 py-2 rounded-lg text-xs text-text-secondary
                      hover:text-red-400 hover:bg-surface-hover cursor-pointer transition-all"
                    title={t("updates.tool_remove_title", "Remove this tool")}
                  >
                    {t("updates.tool_remove_button", "Remove")}
                  </button>
                )}
              </div>
            </div>

            {busy && (
              <div className="mt-3">
                <div className="h-1.5 rounded-full bg-surface-hover overflow-hidden">
                  <div
                    className="h-full bg-mjolnir-gold transition-all duration-200"
                    style={{ width: `${busy.percent}%` }}
                  />
                </div>
                <p className="text-xs text-text-secondary mt-1">{toolProgress(busy)}</p>
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
