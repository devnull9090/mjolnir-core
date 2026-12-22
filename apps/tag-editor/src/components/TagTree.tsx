import { useState } from "react";
import { tagLabel, useEditor } from "../stores/editor-store";
import { copyText } from "../lib/clipboard";
import { showContextMenu } from "./ContextMenu";
import { FileBrowser } from "./FileBrowser";
import { ModPanel } from "./ModPanel";
import { StudioPanel } from "./StudioPanel";
import { TextureExportDialog } from "./TextureExportDialog";

/** What each left-panel mode is for, since six tabs need distinguishing. */
const MODES = [
  { id: "files", label: "files", hint: "Browse every asset by path, like a file dialog" },
  { id: "tags", label: "groups", hint: "Browse tags by their Blam group" },
  { id: "textures", label: "textures", hint: "Browse texture assets only" },
  { id: "sounds", label: "sounds", hint: "Browse the Wwise audio banks" },
  { id: "studio", label: "studio", hint: "Cooked Unreal assets, Megalo gametypes, Level Studio, Radiosity & .map cache" },
  { id: "mod", label: "mod", hint: "Your mod: its changes, test install, export and publish" },
] as const;

/** Left panel: mode tabs, search, and the listing for the chosen mode. */
export function TagTree() {
  const { browse } = useEditor();
  const setBrowse = useEditor((s) => s.setBrowse);
  const project = useEditor((s) => s.project);

  return (
    <div className="flex h-full min-h-0 w-[22rem] shrink-0 flex-col border-r border-border-subtle">
      <div className="flex border-b border-border-subtle">
        {MODES.map((mode) => (
          <button
            key={mode.id}
            type="button"
            onClick={() => setBrowse(mode.id)}
            title={mode.hint}
            className={`relative flex-1 whitespace-nowrap px-2 py-2 text-[11px] uppercase tracking-wide ${
              browse === mode.id
                ? "border-b-2 border-mjolnir-gold text-mjolnir-gold"
                : "text-text-dim hover:text-text-secondary"
            }`}
          >
            {mode.label}
            {mode.id === "mod" && project && (
              // Absolute so the indicator costs no width. Inline, it pushed the
              // label past the tab and wrapped the dot onto its own line.
              <span
                className="absolute right-1 top-1.5 h-1.5 w-1.5 rounded-full bg-mjolnir-gold"
                title={`${project.meta.name} is open`}
              />
            )}
          </button>
        ))}
      </div>
      {browse === "files" ? (
        <FileBrowser />
      ) : browse === "tags" ? (
        <TagList />
      ) : browse === "textures" ? (
        <TextureList />
      ) : browse === "sounds" ? (
        <SoundList />
      ) : browse === "studio" ? (
        <StudioPanel />
      ) : (
        <ModPanel />
      )}
      <InstallFooter />
    </div>
  );
}

/**
 * Which installation is open, and the way to another one.
 *
 * Detection is silent when it works, which leaves no answer to "which copy am
 * I editing?" on a machine with more than one — and no way to switch without
 * hand-editing the settings file.
 */
function InstallFooter() {
  const paks = useEditor((s) => s.paks);
  const changeInstall = useEditor((s) => s.changeInstall);

  // The Paks folder is three levels below the name the user knows the install
  // by, so the folder above `Meteorite` is what gets shown.
  const parts = (paks ?? "").split(/[\\/]/).filter(Boolean);
  const meteorite = parts.lastIndexOf("Meteorite");
  const label = (meteorite > 0 ? parts[meteorite - 1] : parts[parts.length - 1]) ?? "none";

  return (
    <div className="flex items-center gap-2 border-t border-border-subtle px-3 py-2">
      <span
        className="min-w-0 flex-1 truncate font-mono text-[10px] text-text-dim"
        title={paks ?? "No installation open"}
      >
        {label}
      </span>
      <button
        type="button"
        onClick={changeInstall}
        title="Open a different installation of the game"
        className="shrink-0 text-[10px] uppercase tracking-wider text-text-dim hover:text-mjolnir-gold"
      >
        change
      </button>
    </div>
  );
}

/** Group list and tag list. Search spans every group when a query is set. */
function TagList() {
  const { groups, selectedGroup, tags, query, selectedTag } = useEditor();
  const selectGroup = useEditor((s) => s.selectGroup);
  const unreferencedOnly = useEditor((s) => s.unreferencedOnly);
  const unreferencedLoading = useEditor((s) => s.unreferencedLoading);
  const setUnreferencedOnly = useEditor((s) => s.setUnreferencedOnly);
  const openDiff = useEditor((s) => s.openDiff);
  const openRefTree = useEditor((s) => s.openRefTree);
  const openTab = useEditor((s) => s.openTab);
  const openNewTag = useEditor((s) => s.openNewTag);
  const openBatchEdit = useEditor((s) => s.openBatchEdit);
  const search = useEditor((s) => s.search);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-border-subtle p-3">
        <input
          type="search"
          value={query}
          onChange={(e) => void search(e.target.value)}
          placeholder="Search tags…"
          className="w-full border border-border-subtle bg-surface-card px-3 py-2 text-sm outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
        />
        <div className="mt-2 flex items-center gap-2">
          <label
            className="flex items-center gap-2 text-[10px] text-text-dim"
            title="Only tags no other tag's body references. A tag the Unreal side loads directly — a scenario, the globals — is unreferenced by this measure and still in use. The first use builds the reverse index, which takes a while."
          >
            <input
              type="checkbox"
              checked={unreferencedOnly}
              onChange={(e) => void setUnreferencedOnly(e.target.checked)}
            />
            unreferenced only
            {unreferencedLoading && <span className="text-mjolnir-gold">scanning…</span>}
          </label>
          <button
            type="button"
            onClick={openBatchEdit}
            title="Search fields across a tag group and batch-edit values"
            className="ml-auto border border-border-subtle px-2 py-0.5 font-mono text-[10px] text-text-secondary hover:border-mjolnir-gold hover:text-mjolnir-gold"
          >
            batch edit…
          </button>
        </div>
      </div>

      <div className="flex min-h-0 flex-1">
        <ul className="w-40 shrink-0 overflow-y-auto border-r border-border-subtle">
          {groups.map((g) => (
            <li key={g.group}>
              <button
                type="button"
                onClick={() => void selectGroup(g.group)}
                className={`flex w-full items-baseline justify-between px-3 py-1.5 text-left text-xs transition-colors hover:bg-surface-hover ${
                  selectedGroup === g.group
                    ? "bg-surface-card text-mjolnir-gold"
                    : "text-text-secondary"
                }`}
                title={`${g.group} (${g.four_cc})`}
              >
                <span className="truncate">{g.group}</span>
                <span className="ml-2 shrink-0 font-mono text-[10px] text-text-dim">
                  {g.count}
                </span>
              </button>
            </li>
          ))}
        </ul>

        <ul className="min-w-0 flex-1 overflow-y-auto">
          {tags.map((t) => {
            // The tag name is the tail of the path, so showing the head and
            // truncating the end makes every tag in a directory look alike.
            const cut = t.short.lastIndexOf("/");
            const dir = cut < 0 ? "" : t.short.slice(0, cut);
            const name = cut < 0 ? t.short : t.short.slice(cut + 1);
            return (
              <li key={t.index}>
                <button
                  type="button"
                  onClick={() =>
                    void openTab("tag", t.index, tagLabel(t), { group: t.group, path: t.short })
                  }
                  onContextMenu={(e) =>
                    showContextMenu(e, [
                      {
                        label: "Open",
                        action: () =>
                          void openTab("tag", t.index, tagLabel(t), {
                            group: t.group,
                            path: t.short,
                          }),
                      },
                      { label: "Copy Path", action: () => void copyText(t.short) },
                      {
                        label: "New Tag From This…",
                        action: () =>
                          openNewTag({ index: t.index, group: t.group, short: t.short }),
                      },
                      "separator",
                      {
                        label: "Compare With Open Tag",
                        action: () => selectedTag !== null && void openDiff(selectedTag, t.index),
                        disabled:
                          selectedTag === null ||
                          selectedTag === t.index ||
                          useEditor.getState().tag?.group !== t.group,
                        title:
                          selectedTag === null
                            ? "Open a tag of the same group first"
                            : "Field-by-field diff: the open tag as A, this one as B",
                      },
                      {
                        label: "References…",
                        action: () => void openRefTree(t.index),
                        title: "What this tag references, a few levels deep",
                      },
                    ])
                  }
                  className={`flex w-full items-baseline px-3 py-1.5 text-left font-mono text-xs transition-colors hover:bg-surface-hover ${
                    selectedTag === t.index
                      ? "bg-surface-card text-mjolnir-gold"
                      : "text-text-secondary"
                  }`}
                  title={t.short}
                >
                  <span className="min-w-0 flex-1 truncate">{name}</span>
                  {dir && (
                    <span
                      className="ml-2 min-w-0 shrink truncate text-[10px] text-text-dim"
                      dir="rtl"
                    >
                      {dir}
                    </span>
                  )}
                  {query && (
                    <span className="ml-2 shrink-0 text-[10px] text-text-dim">
                      {t.group}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
          {tags.length === 0 && (
            <li className="px-3 py-4 text-xs text-text-dim">
              {selectedGroup || query ? "No tags." : "Select a group."}
            </li>
          )}
        </ul>
      </div>
    </div>
  );
}

/** Texture asset list with search. */
function TextureList() {
  const { textures, textureQuery, selectedTexture } = useEditor();
  const searchTextures = useEditor((s) => s.searchTextures);
  const openTab = useEditor((s) => s.openTab);
  const run = useEditor((s) => s.textureExport);
  const [exporting, setExporting] = useState(false);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {exporting && <TextureExportDialog onClose={() => setExporting(false)} />}
      <div className="border-b border-border-subtle p-3">
        <input
          type="search"
          value={textureQuery}
          onChange={(e) => void searchTextures(e.target.value)}
          placeholder="Search textures…"
          className="w-full border border-border-subtle bg-surface-card px-3 py-2 text-sm outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
        />
        <button
          type="button"
          onClick={() => setExporting(true)}
          title="Save every texture this search matches to a folder"
          className="mt-2 w-full border border-mjolnir-gold/60 px-2 py-1 text-[11px] text-mjolnir-gold hover:bg-mjolnir-gold/10"
        >
          {run?.running
            ? `Exporting ${run.done.toLocaleString()} of ${run.total.toLocaleString()}…`
            : textureQuery.trim()
              ? "Export matching textures…"
              : "Export all textures…"}
        </button>
      </div>
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {textures.map((t) => {
          const cut = t.path.lastIndexOf("/");
          const dir = cut < 0 ? "" : t.path.slice(0, cut);
          const name = cut < 0 ? t.path : t.path.slice(cut + 1);
          return (
            <li key={t.index}>
              <button
                type="button"
                onClick={() =>
                  void openTab("texture", t.index, t.path.split("/").pop() ?? t.path, {
                    path: t.path,
                  })
                }
                onContextMenu={(e) =>
                  showContextMenu(e, [
                    {
                      label: "Open",
                      action: () =>
                        void openTab("texture", t.index, t.path.split("/").pop() ?? t.path, {
                          path: t.path,
                        }),
                    },
                    { label: "Copy Path", action: () => void copyText(t.path) },
                  ])
                }
                className={`flex w-full items-baseline px-3 py-1.5 text-left font-mono text-xs transition-colors hover:bg-surface-hover ${
                  selectedTexture === t.index
                    ? "bg-surface-card text-mjolnir-gold"
                    : "text-text-secondary"
                }`}
                title={t.path}
              >
                <span className="min-w-0 flex-1 truncate">{name}</span>
                {dir && (
                  <span
                    className="ml-2 min-w-0 shrink truncate text-[10px] text-text-dim"
                    dir="rtl"
                  >
                    {dir}
                  </span>
                )}
              </button>
            </li>
          );
        })}
        {textures.length === 0 && (
          <li className="px-3 py-4 text-xs text-text-dim">No textures found.</li>
        )}
      </ul>
    </div>
  );
}

/**
 * Wwise audio list with search.
 *
 * Wwise names its media by numeric short ID. Where a cooked event package
 * claims one, its event name leads the row and the ID drops to a subtitle;
 * unclaimed media has nothing better to show than the number.
 */
function SoundList() {
  const { sounds, soundQuery, selectedSound, soundsLoading } = useEditor();
  const searchSounds = useEditor((s) => s.searchSounds);
  const openTab = useEditor((s) => s.openTab);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-border-subtle p-3">
        <input
          type="search"
          value={soundQuery}
          onChange={(e) => void searchSounds(e.target.value)}
          placeholder="Search sounds by ID or language…"
          className="w-full border border-border-subtle bg-surface-card px-3 py-2 text-sm outline-none placeholder:text-text-dim focus:border-mjolnir-gold"
        />
      </div>
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {sounds.map((s) => {
          const id = s.path.split("/").pop() ?? s.path;
          return (
            <li key={s.index}>
              <button
                type="button"
                onClick={() => void openTab("sound", s.index, s.event ?? id, { path: s.path })}
                onContextMenu={(e) =>
                  showContextMenu(e, [
                    {
                      label: "Open",
                      action: () =>
                        void openTab("sound", s.index, s.event ?? id, { path: s.path }),
                    },
                    { label: "Copy Path", action: () => void copyText(s.path) },
                  ])
                }
                className={`flex w-full items-center px-3 py-1.5 text-left font-mono text-xs transition-colors hover:bg-surface-hover ${
                  selectedSound === s.index
                    ? "bg-surface-card text-mjolnir-gold"
                    : "text-text-secondary"
                }`}
                title={s.event ? `${s.event}\n${s.path}` : s.path}
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate">{s.event ?? id}</span>
                  {s.event && (
                    <span className="block truncate text-[10px] text-text-dim">{id}</span>
                  )}
                </span>
                <span className="ml-2 shrink-0 text-[10px] text-text-dim">
                  {s.language ?? "shared"}
                </span>
              </button>
            </li>
          );
        })}
        {sounds.length === 0 &&
          // The first listing builds the name index, which takes seconds; an
          // empty list has to say "waiting", not "none".
          (soundsLoading ? (
            <li className="flex items-center gap-2 px-3 py-4 text-xs text-text-dim">
              <span
                className="inline-block h-3 w-3 shrink-0 animate-spin rounded-full border border-text-dim border-t-transparent"
                aria-hidden="true"
              />
              Reading the sound banks…
            </li>
          ) : (
            <li className="px-3 py-4 text-xs text-text-dim">No sounds found.</li>
          ))}
      </ul>
    </div>
  );
}
