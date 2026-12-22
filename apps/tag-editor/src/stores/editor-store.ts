import { create } from "zustand";
import {
  api,
  type DirEntry,
  type EditResult,
  type ExportView,
  type GroupSummary,
  type HubStatus,
  type LinkStart,
  type LinkedAsset,
  type LiveStatus,
  type LoadedTag,
  type CensusProgress,
  type NodeView,
  type ProjectView,
  type PublishView,
  type RefHit,
  type RefQuery,
  type SigningStatus,
  type SoundSummary,
  type SoundView,
  type TagAudio,
  type TagSummary,
  type TagView,
  type TestView,
  type TextureSummary,
  type TextureView,
  type SwapReport,
  type ScriptView,
  type CompileReport,
  type ElementClip,
  type PasteReport,
  type DiffView,
  type RefNode,
  LevelExportSummary,
  type TextureExportSummary,
  type TextureFormat,
} from "../lib/api";
import { copyText } from "../lib/clipboard";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "../lib/mock";
import { nodeAtPath, staleLiveNote } from "../lib/fields";
import {
  loadStoredSession,
  markSessionRestored,
  scheduleSaveSession,
  type PersistedTab,
} from "../lib/session";
import { dropTabUi, seedTabUi, tabUi, type TabUiState } from "../lib/tab-ui";

/** A bulk texture export: under way, or finished with a summary or an error. */
export type TextureExportState = {
  running: boolean;
  done: number;
  total: number;
  dest: string;
  summary: TextureExportSummary | null;
  error: string | null;
};

type Status = "idle" | "detecting" | "opening" | "ready" | "error";

/** How a tag's fields are drawn: the Guerilla-style form or the flat tree.
 *  A preference, remembered across tags and launches. */
export type FieldsView = "form" | "tree";
/** A view only some groups offer: a scenario's script or world, an object's
 *  model. Chosen per tab, so it never follows the user into a tag that has
 *  nothing to show in it. */
export type SpecialView = "script" | "model" | "world";
export type ViewMode = FieldsView | SpecialView;

/** Groups whose geometry and/or jmad animations the Model view can draw. */
export const MODEL_GROUPS = [
  "model",
  "collision_model",
  "skeleton_model",
  "model_animation_graph",
  "biped",
  "vehicle",
  "weapon",
  "scenery",
  "crate",
  "equipment",
  "projectile",
  "device_machine",
  "device_control",
];

/** One open document or studio tool, shown as a tab. */
export type Tab = {
  id: number;
  kind: "tag" | "texture" | "sound" | "mesh" | "ue_asset" | "megalo" | "level_studio";
  /** Catalog index within its kind (-1 for studio/UE package tools). */
  index: number;
  label: string;
  /** Blam group, for tags — half of the identity that survives game updates. */
  group?: string;
  /** A tag's short path, or an asset's virtual path; stamped at open where the
   *  caller has it, else by the activation peek. Session persistence keys on
   *  it, so a tab without one simply does not survive a relaunch. */
  path?: string;
  /** The special view this tab is showing instead of its fields, if any. */
  view?: SpecialView;
};

const VIEW_KEY = "tag-editor-view";
/** Whether angles show in degrees; the tag always holds radians. */
const DEGREES_KEY = "tag-editor-degrees";
/** Whether the layout's padding and markers are shown. */
const EXPERT_KEY = "tag-editor-expert";

function storedViewMode(): FieldsView {
  return localStorage.getItem(VIEW_KEY) === "tree" ? "tree" : "form";
}

/** The view the active tab is showing: its own special view if it chose
 *  one, else the fields preference. A selector, for `useEditor`. */
export function activeViewMode(s: {
  tabs: Tab[];
  activeTab: number | null;
  viewMode: FieldsView;
}): ViewMode {
  return s.tabs.find((t) => t.id === s.activeTab)?.view ?? s.viewMode;
}

/** A tag identity that survives game updates, unlike a catalog index. */
export type RecentTag = { group: string; short: string; label: string };

const RECENTS_KEY = "tag-editor-recents";
const RECENTS_MAX = 20;

function storedRecents(): RecentTag[] {
  try {
    const parsed = JSON.parse(localStorage.getItem(RECENTS_KEY) ?? "[]");
    return Array.isArray(parsed)
      ? parsed.filter((r) => r && typeof r.group === "string" && typeof r.short === "string")
      : [];
  } catch {
    return [];
  }
}

/** The key `refStatus` files a reference under. NUL never appears in either
 *  half, so the pair round-trips without escaping. */
export function refKey(group: string, path: string): string {
  return group + "\u0000" + path;
}

/** Every distinct non-empty reference in a tag's field tree. */
function collectRefs(nodes: NodeView[], out: Map<string, RefQuery>) {
  for (const n of nodes) {
    if (n.reference && n.reference.path !== "" && !out.has(refKey(n.reference.group, n.reference.path))) {
      out.set(refKey(n.reference.group, n.reference.path), {
        group: n.reference.group,
        path: n.reference.path,
      });
    }
    collectRefs(n.children, out);
  }
}

/** How far back the Alt+Left trail reaches. */
const HISTORY_MAX = 100;

/** Set while goBack/goForward drive openTab, so re-activating a visited tab
 *  does not also record a new visit. Module state, not store state: it spans
 *  one openTab call and nothing renders it. */
let navigatingHistory = false;

/** Decoded textures kept per tab; bounded because the PNGs are large. */
const TEXTURE_CACHE_MAX = 8;

let nextTabId = 1;

type EditorState = {
  status: Status;
  error: string | null;
  paks: string | null;
  oodle: string | null;
  note: string | null;
  /** True once an installation has opened, so the setup form knows it is a
   *  change of mind rather than a first run and can be backed out of. */
  opened: boolean;

  groups: GroupSummary[];
  selectedGroup: string | null;
  tags: TagSummary[];
  query: string;

  /** Open documents and the one currently shown. */
  tabs: Tab[];
  activeTab: number | null;
  openTab: (
    kind: Tab["kind"],
    index: number,
    label: string,
    ident?: { group?: string; path: string },
  ) => Promise<void>;
  activateTab: (id: number) => Promise<void>;
  closeTab: (id: number) => void;
  closeOtherTabs: (id: number) => void;
  closeTabsRight: (id: number) => void;
  /** Tag indices with unexported edits, for the tab dirty markers. */
  dirtyTags: Record<number, boolean>;

  selectedTag: number | null;
  /** Mesh catalog index shown by the active mesh tab, if any. */
  selectedMesh: number | null;
  tag: TagView | null;
  tagLoading: boolean;
  /** Packages the current tag imports, resolved to openable things. */
  tagLinks: LinkedAsset[];
  /** The last edit applied, so the UI can confirm what it did. */
  lastEdit: EditResult | null;
  editError: string | null;

  /**
   * Live mode: mirror every accepted edit into the running game as well as the
   * project, so a number can be tuned without a bake and a restart.
   *
   * Off by default and never implied. It writes into another process's memory,
   * which is a thing to opt into deliberately rather than inherit from a
   * previous session.
   */
  live: LiveStatus | null;
  liveOn: boolean;
  /** Set while a poke is in flight; the first one for a tag takes minutes. */
  livePoking: boolean;
  /** What the last poke did, or why it could not. */
  liveNote: string | null;
  /** Set when the last poke landed on a field the running game does not
   *  read — it reads a runtime copy computed at load — so nothing visible
   *  changes until the tag reloads. */
  liveStale: string | null;
  /**
   * The last census: every tag found loaded in the running game, in one sweep
   * of its memory. Locating them all at once costs what locating one used to,
   * makes every found tag poke-instant, and names the level the player is in.
   */
  liveLoaded: LoadedTag[];
  /** The same tags as a catalog-index set, for badging browser rows. */
  liveLoadedSet: Set<number>;
  /** Set while a census sweep is running. */
  liveScanning: boolean;
  refreshLive: () => Promise<void>;
  setLiveOn: (on: boolean) => void;
  censusLive: () => Promise<void>;
  /** Read the engine's object table: the level and what is present, in about
   *  a second and with no sweep. Runs when live mode is armed. */
  probeLive: () => Promise<void>;

  /** How the inspector renders a tag's fields: Guerilla-style form or a flat
   *  field tree. The special views live on the tab that chose them; see
   *  [activeViewMode] for what is actually on screen. */
  viewMode: FieldsView;
  /** Show and type angles in degrees rather than the radians the tag holds. */
  degrees: boolean;
  setDegrees: (on: boolean) => void;
  /** Show every byte of the layout: padding and markers as raw bytes. */
  expert: boolean;
  setExpert: (on: boolean) => Promise<void>;
  /** Re-read the active tag. The form calls it when a block's selected
   *  element lies outside the elements read, so the read pages to it. */
  refreshTag: () => Promise<void>;
  /** Switch the active tab's view. A fields view also becomes the remembered
   *  preference; a special view is the active tab's alone. */
  setViewMode: (mode: ViewMode) => void;

  /** What the left panel browses: assets, tag groups, textures, sounds, studio, or the mod. */
  browse: "files" | "tags" | "textures" | "sounds" | "studio" | "mod";
  setBrowse: (browse: "files" | "tags" | "textures" | "sounds" | "studio" | "mod") => void;

  /** The open mod project; edits autosave into it while one is open. */
  project: ProjectView | null;
  projectError: string | null;
  /** Which long-running mod action is in flight, to disable its button. */
  projectBusy: "export" | "test" | "untest" | "publish" | null;
  exportResult: ExportView | null;
  testResult: TestView | null;
  publishResult: PublishView | null;
  hub: HubStatus | null;
  /** This device's signing key, shown in the publish section. */
  signing: SigningStatus | null;
  loadSigning: () => Promise<void>;
  refreshProject: () => Promise<void>;
  newProject: (
    dir: string,
    name: string,
    slug: string,
    version: string,
    summary: string,
  ) => Promise<boolean>;
  openProject: (dir: string) => Promise<boolean>;
  closeProject: () => Promise<void>;
  saveProjectMeta: (
    name: string,
    slug: string,
    version: string,
    summary: string,
  ) => Promise<boolean>;
  /** Revert by identity, so stale edits without a catalog index can go too. */
  revertProjectEdit: (group: string, tag: string, field: string | null) => Promise<void>;
  /** The New Tag dialog: the tag it would clone, or null while closed. */
  newTagFrom: { index: number; group: string; short: string } | null;
  openNewTag: (from: { index: number; group: string; short: string }) => void;
  closeNewTag: () => void;
  /** Create the clone. Resolves to a problem to show, or null on success. */
  createNewTag: (path: string, assetReference: string) => Promise<string | null>;
  cloneWithDeps: (
    path: string,
    assetReference: string,
    depIndices: number[],
    suffix: string,
  ) => Promise<{ ok: true; created: number; repointed: number; warnings: string[] } | { ok: false; error: string }>;
  removeNewTag: (group: string, tag: string) => Promise<void>;
  exportMod: () => Promise<void>;
  /** Bake even when an edit sets a string id the shipped registry lacks. */
  allowUnknownStringIds: boolean;
  setAllowUnknownStringIds: (allow: boolean) => void;
  testMod: () => Promise<void>;
  untestMod: () => Promise<void>;
  publishMod: (changelog: string) => Promise<void>;
  loadHub: () => Promise<void>;
  setHubKey: (key: string) => Promise<boolean>;
  /** A link waiting on the browser, with how it ended if it did. */
  link: (LinkStart & { status: "pending" | "denied" | "expired" }) | null;
  /**
   * Start linking. Returns the page to open so the caller can send the user
   * there; polling continues in the background until it resolves, the code
   * expires, or `cancelHubLink` is called.
   */
  startHubLink: () => Promise<LinkStart | null>;
  cancelHubLink: () => void;
  unlinkHub: () => Promise<void>;

  /** Virtual filesystem browser: current directory and its listing. */
  dir: string;
  entries: DirEntry[];
  dirLoading: boolean;
  fileQuery: string;
  openDir: (path: string) => Promise<void>;
  searchFiles: (query: string) => Promise<void>;
  textures: TextureSummary[];
  textureQuery: string;
  searchTextures: (query: string) => Promise<void>;
  selectedTexture: number | null;
  texture: TextureView | null;
  textureLoading: boolean;
  textureError: string | null;
  exportTexture: (dest: string) => Promise<number | null>;
  /** The bulk export under way or last finished, kept here so closing the
   *  dialog does not lose it. */
  textureExport: TextureExportState | null;
  exportTextures: (query: string, dest: string, format: TextureFormat, mip: number) => Promise<void>;
  cancelTextureExport: () => Promise<void>;
  clearTextureExport: () => void;
  /** Write the shown mesh as a `.glb`. */
  exportMesh: (dest: string) => Promise<number | null>;
  /** Export the selected scenario's Unreal geometry as glTF cells into a folder. */
  exportLevel: (dest: string, nanite: boolean, hlod: boolean) => Promise<LevelExportSummary | null>;
  /** Set while a swap is re-encoding, which takes seconds on a large texture. */
  textureSwapping: boolean;
  /** What the last applied swap did, cleared when another texture is opened. */
  swapReport: SwapReport | null;
  swapTexture: (image: string) => Promise<void>;
  revertTexture: () => Promise<void>;

  /** The open scenario's Blam script, loaded on demand. */
  scripts: ScriptView | null;
  scriptsLoading: boolean;
  scriptsError: string | null;
  /** Which source file the script view is showing. */
  scriptFile: string | null;
  loadScripts: () => Promise<void>;
  setScriptFile: (name: string) => void;
  exportScript: (dest: string, name: string) => Promise<number | null>;

  /** Source the user has changed but not applied, by file name. */
  scriptDrafts: Record<string, string>;
  /** What the last compile said. Null before one has run. */
  scriptReport: CompileReport | null;
  scriptCompiling: boolean;
  /** Whether this scenario's script is part of the mod. */
  scriptApplied: boolean;
  editScript: (name: string, text: string) => void;
  compileScripts: () => Promise<void>;
  applyScripts: () => Promise<boolean>;
  revertScripts: () => Promise<void>;
  discardScriptDrafts: () => void;
  sounds: SoundSummary[];
  soundQuery: string;
  /** A listing is in flight; an empty list means "not yet", not "none". */
  soundsLoading: boolean;
  searchSounds: (query: string) => Promise<void>;
  selectedSound: number | null;
  sound: SoundView | null;
  soundLoading: boolean;
  soundError: string | null;
  exportSound: (dest: string) => Promise<number | null>;

  detect: () => Promise<void>;
  open: (paks: string, oodle: string) => Promise<void>;
  /** Show the setup form again, to point the editor at another installation. */
  changeInstall: () => void;
  /** Back out of that, leaving the open installation as it was. */
  cancelChange: () => void;
  selectGroup: (group: string) => Promise<void>;
  search: (query: string) => Promise<void>;
  setField: (path: string, value: string) => Promise<boolean>;
  /** Add, duplicate or remove one element of the block at `path`. */
  editElements: (
    path: string,
    op: "add" | "remove" | "duplicate" | "insert",
    element?: number,
  ) => Promise<boolean>;
  /** The element last copied, to paste into a block of the same kind. */
  elementClipboard: ElementClip | null;
  copyElement: (path: string, element: number) => Promise<void>;
  /** Paste the clipboard element at `at`, or append when null. */
  pasteElement: (path: string, at: number | null) => Promise<boolean>;
  copyBlockTsv: (path: string) => Promise<void>;
  /** The block a TSV paste dialog is open for. */
  tsvPaste: { path: string; label: string } | null;
  openTsvPaste: (path: string, label: string) => void;
  closeTsvPaste: () => void;
  /** Resolves to a problem to show, or null on success. */
  pasteBlockTsv: (tsv: string, replace: boolean) => Promise<string | null>;

  /** The diff dialog's contents while one is open. */
  diff: DiffView | null;
  diffLoading: boolean;
  /** Compare two tags of one group, pending edits included. */
  openDiff: (a: number, b: number) => Promise<void>;
  /** Compare the active tag as shipped against the mod's edits. */
  openDiffEdits: () => Promise<void>;
  closeDiff: () => void;

  /** Batch field search & bulk edit dialog open state. */
  batchEditOpen: boolean;
  openBatchEdit: () => void;
  closeBatchEdit: () => void;
  reloadOpenTag: () => Promise<void>;

  /** The reference tree dialog's contents while one is open. */
  refTree: RefNode | null;
  refTreeLoading: boolean;
  refTreeDepth: number;
  refTreeIndex: number | null;
  openRefTree: (index: number) => Promise<void>;
  loadRefTree: (depth: number) => Promise<void>;
  closeRefTree: () => void;

  /** Show only the group's tags that no tag body references. */
  unreferencedOnly: boolean;
  unreferencedLoading: boolean;
  setUnreferencedOnly: (on: boolean) => Promise<void>;
  /** Open the tag a reference points at, given its four-CC and Blam path. */
  followReference: (fourCc: string, path: string) => Promise<boolean>;
  /** Where each of the open tag's references lands, keyed by [refKey]. A null
   *  value is a resolved answer of "nowhere": the reference is broken. A
   *  missing key means the batch has not answered yet. */
  refStatus: Record<string, RefHit | null>;

  /** The visited-document trail behind Alt+Left / Alt+Right. */
  history: { kind: Tab["kind"]; index: number; label: string }[];
  /** Cursor into `history`: where the user currently stands. */
  historyAt: number;
  goBack: () => void;
  goForward: () => void;

  /** Whether the Ctrl+P quick-open palette is up. */
  quickOpen: boolean;
  setQuickOpen: (open: boolean) => void;
  /** Recently opened tags, newest first, persisted across launches. */
  recents: RecentTag[];
  /** Open a recent by identity; quietly drops it if a game update removed it. */
  openRecent: (r: RecentTag) => Promise<void>;

  /** Tags whose bodies reference the open tag; null until asked for. */
  reverseRefs: TagSummary[] | null;
  reverseRefsLoading: boolean;
  reverseRefsError: string | null;
  loadReverseRefs: () => Promise<void>;

  /** What the open sound tag can play; null until asked for. */
  tagAudio: TagAudio | null;
  tagAudioLoading: boolean;
  tagAudioError: string | null;
  loadTagAudio: () => Promise<void>;
  pokeLive: (index: number, path: string, value: string) => Promise<void>;
  revertField: (path: string) => Promise<void>;
  revertTag: () => Promise<void>;
  /** Step the active tag's edits back or forward through its journal. */
  undoEdit: () => Promise<void>;
  redoEdit: () => Promise<void>;
  exportTag: (dest: string) => Promise<number | null>;
};

/** Tab label for a tag: Guerilla-style `name.group`. */
export function tagLabel(t: { short: string; group: string }): string {
  const tail = t.short.split("/").pop() ?? t.short;
  return `${tail}.${t.group}`;
}

const textureCache = new Map<number, TextureView>();

/** The catalog index of the tag in the active tab, if there is one. */
function activeTagIndex(s: EditorState): number | null {
  const tab = s.tabs.find((t) => t.id === s.activeTab);
  return tab && tab.kind === "tag" ? tab.index : null;
}

/**
 * Every source file as it currently stands, drafts applied.
 *
 * The decompiled fallback is left out: it is a rendering of the tree, not
 * source the scenario carries, and compiling it back in would silently make it
 * the mod's source of truth.
 */
function scriptFilesFor(s: EditorState): [string, string][] {
  const files = s.scripts?.source_files ?? [];
  return files
    .filter((f) => !f.name.startsWith("<"))
    .map((f) => [f.name, s.scriptDrafts[f.name] ?? f.text] as [string, string]);
}

export const useEditor = create<EditorState>((set, get) => {
  /** Load a tag into the active-content slots. */
  async function loadTag(index: number) {
    set({
      selectedTag: index,
      selectedTexture: null,
      tagLoading: true,
      tag: null,
      tagLinks: [],
      refStatus: {},
      reverseRefs: null,
      reverseRefsLoading: false,
      reverseRefsError: null,
      tagAudio: null,
      tagAudioLoading: false,
      tagAudioError: null,
      lastEdit: null,
      // The note belongs to the tag that was open; the toggle does not.
      liveNote: null,
      liveStale: null,
      editError: null,
    });
    let tag: TagView;
    try {
      tag = await readTagView(index);
      set((s) => ({
        tag,
        tagLoading: false,
        dirtyTags: { ...s.dirtyTags, [index]: tag.edited.length > 0 },
      }));
    } catch (e) {
      set({ error: String(e), tagLoading: false });
      return;
    }
    // Reference validation and import links arrive after the tag; neither
    // blocks it.
    await resolveTagRefs(index, tag);
    try {
      const links = await api.tagLinks(index);
      if (get().selectedTag === index) set({ tagLinks: links });
    } catch {
      // A tag without a readable package header simply shows no links.
    }
  }

  /**
   * Validate every reference field of a just-read tag in one batched call,
   * filing the answers under [refKey]. Guarded on the selection so a slow
   * answer for a tag the user already left changes nothing.
   */
  async function resolveTagRefs(index: number, tag: TagView) {
    const wanted = new Map<string, RefQuery>();
    collectRefs(tag.fields, wanted);
    if (wanted.size === 0) return;
    try {
      const hits = await api.resolveRefs([...wanted.values()]);
      if (get().selectedTag === index) {
        const refStatus: Record<string, RefHit | null> = {};
        [...wanted.keys()].forEach((k, i) => {
          refStatus[k] = hits[i] ?? null;
        });
        set({ refStatus });
      }
    } catch {
      // With no answer the fields simply carry no badge either way.
    }
  }

  /** Load a texture into the active-content slots, via the cache. */
  async function loadTexture(index: number) {
    // The report describes one swap of one texture, so it does not survive
    // moving to another.
    set({
      selectedTexture: index,
      selectedTag: null,
      textureError: null,
      swapReport: null,
    });
    const cached = textureCache.get(index);
    if (cached) {
      set({ texture: cached, textureLoading: false });
      return;
    }
    set({ textureLoading: true, texture: null });
    try {
      const texture = await api.readTexture(index);
      textureCache.set(index, texture);
      while (textureCache.size > TEXTURE_CACHE_MAX) {
        const oldest = textureCache.keys().next().value;
        if (oldest === undefined) break;
        textureCache.delete(oldest);
      }
      // Only show it if this tab is still the active one.
      if (get().selectedTexture === index) {
        set({ texture, textureLoading: false });
      }
    } catch (e) {
      if (get().selectedTexture === index) {
        set({ textureError: String(e), textureLoading: false });
      }
    }
  }

  /** Load a sound's header into the active-content slots. */
  async function loadSound(index: number) {
    set({
      selectedSound: index,
      selectedTag: null,
      selectedTexture: null,
      soundError: null,
      soundLoading: true,
      sound: null,
    });
    try {
      const sound = await api.readSound(index);
      // Only show it if this tab is still the active one.
      if (get().selectedSound === index) set({ sound, soundLoading: false });
    } catch (e) {
      if (get().selectedSound === index) {
        set({ soundError: String(e), soundLoading: false });
      }
    }
  }

  /**
   * Bring back the last session's tabs, resolved from identity to today's
   * catalog. A tab a game update removed drops silently, the way a stale
   * recent does. Only the tab that ends up active loads anything; the rest
   * sit as labels until clicked, exactly like background tabs in a session.
   */
  async function restoreSession() {
    try {
      // First open only. Switching installations mid-session keeps whatever
      // tabs are up rather than resurrecting last week's.
      if (get().tabs.length > 0) return;
      const stored = loadStoredSession();
      if (!stored || stored.tabs.length === 0) return;

      // Tags resolve in one batched call; assets by exact kind-and-path
      // match in the virtual filesystem.
      const tagRows = stored.tabs.filter((r) => r.kind === "tag");
      const tagHits =
        tagRows.length > 0
          ? await api.resolveRefs(tagRows.map((r) => ({ group: r.group ?? "", path: r.path })))
          : [];
      const tagIndex = new Map<PersistedTab, number>();
      tagRows.forEach((r, i) => {
        const hit = tagHits[i];
        if (hit) tagIndex.set(r, hit.index);
      });
      const assetIndex = new Map<PersistedTab, number>();
      await Promise.all(
        stored.tabs
          .filter((r) => r.kind !== "tag")
          .map(async (r) => {
            try {
              const entries = await api.searchFiles(r.path);
              const entry = entries.find((e) => e.kind === r.kind && e.path === r.path);
              if (entry && entry.index !== null) assetIndex.set(r, entry.index);
            } catch {
              // Unresolvable is the same as removed: the tab drops.
            }
          }),
      );

      const tabs: Tab[] = [];
      const seeds: [number, TabUiState][] = [];
      let activeId: number | null = null;
      stored.tabs.forEach((row, at) => {
        const index = row.kind === "tag" ? tagIndex.get(row) : assetIndex.get(row);
        if (index === undefined) return;
        const tab: Tab = {
          id: nextTabId++,
          kind: row.kind,
          index,
          label: row.label,
          group: row.group ?? undefined,
          path: row.path,
        };
        tabs.push(tab);
        if (row.ui) seeds.push([tab.id, row.ui]);
        if (at === stored.active) activeId = tab.id;
      });
      if (tabs.length === 0) return;
      for (const [id, ui] of seeds) seedTabUi(id, ui);
      set({ tabs });

      // Dirty dots for tabs that will not load yet: the open project already
      // knows which tags carry edits.
      const changes = get().project?.changes ?? [];
      const dirtyTags: Record<number, boolean> = {};
      for (const c of changes) {
        if (c.index !== null && c.edits.length > 0) dirtyTags[c.index] = true;
      }
      if (Object.keys(dirtyTags).length > 0) {
        set((s) => ({ dirtyTags: { ...s.dirtyTags, ...dirtyTags } }));
      }

      await get().activateTab(activeId ?? tabs[tabs.length - 1].id);
    } catch {
      // A failed restore leaves a blank slate and the stored session intact
      // for the next launch.
    } finally {
      markSessionRestored();
    }
  }

  /** Re-read the active tag after project-level changes touch its edits. */
  /** Reload whichever tag lists could show a tag of `group`, after the set
   *  of tags changed under them. */
  function refreshTagLists(group: string) {
    const { selectedGroup, query, browse } = get();
    if (query.trim()) void get().search(query);
    else if (selectedGroup === group) void get().selectGroup(group);
    if (browse === "files") {
      if (get().fileQuery.trim()) void get().searchFiles(get().fileQuery);
      else void get().openDir(get().dir);
    }
  }

  /** Close the documents of the open project's new tags — the catalog drops
   *  them when the project goes. */
  function closeNewTagTabs() {
    const added = get().project?.new_tags ?? [];
    if (added.length === 0) return;
    for (const t of get().tabs) {
      if (t.kind === "tag" && added.some((a) => a.index === t.index)) get().closeTab(t.id);
    }
  }

  /** The tag as the current view options want it. Each block's selected
   *  element goes along, so a block past its first page is read from the
   *  page the form is showing. */
  function readTagView(index: number) {
    const { tabs, activeTab } = get();
    const tab = tabs.find((t) => t.id === activeTab);
    const windows: Record<string, number> = {};
    if (tab && tab.kind === "tag" && tab.index === index) {
      for (const [path, element] of Object.entries(tabUi(tab.id).element)) {
        if (element > 0) windows[path] = element;
      }
    }
    return api.readTag(index, get().expert, windows);
  }

  /** Re-read the tag after a paste and report what the paste did in the edit
   *  bar; fields that would not take their value are the error line. */
  async function afterPaste(index: number, path: string, report: PasteReport) {
    const tag = await readTagView(index);
    const skipped =
      report.skipped.length === 0
        ? null
        : `${report.skipped.length} field${report.skipped.length === 1 ? "" : "s"} kept ` +
          `their value: ${report.skipped
            .slice(0, 3)
            .map((s) => `${s.path} (${s.reason})`)
            .join("; ")}${report.skipped.length > 3 ? "; …" : ""}`;
    set((s) => ({
      tag,
      lastEdit: {
        path: `${path}[${report.element}]`,
        type: "paste",
        before: `${report.elements} element${report.elements === 1 ? "" : "s"} added`,
        after: `${report.applied} field${report.applied === 1 ? "" : "s"} set, ${report.unchanged} already matched`,
        changed_bytes: report.applied,
      },
      editError: skipped,
      dirtyTags: { ...s.dirtyTags, [index]: tag.edited.length > 0 },
    }));
    if (get().project) void get().refreshProject();
  }

  /** One undo or redo step on the active tag, then re-read it. A journal
   *  with nothing left is not an error worth showing. */
  async function stepHistory(step: (index: number) => Promise<unknown>) {
    const index = get().selectedTag;
    if (index === null) return;
    try {
      await step(index);
    } catch {
      return;
    }
    const tag = await readTagView(index);
    set((s) => ({
      tag,
      lastEdit: null,
      editError: null,
      dirtyTags: { ...s.dirtyTags, [index]: tag.edited.length > 0 },
    }));
    if (get().project) void get().refreshProject();
  }

  async function refreshActiveTag() {
    const { tabs, activeTab } = get();
    const tab = tabs.find((t) => t.id === activeTab);
    if (!tab || tab.kind !== "tag") return;
    try {
      const tag = await readTagView(tab.index);
      set((s) => ({
        tag,
        dirtyTags: { ...s.dirtyTags, [tab.index]: tag.edited.length > 0 },
      }));
    } catch {
      // The next explicit load will report whatever went wrong.
    }
  }

  return {
    // Detection starts as soon as the app mounts, so that is the honest
    // starting state; `idle` means detection ran and found nothing.
    status: "detecting",
    error: null,
    paks: null,
    oodle: null,
    note: null,
    opened: false,

    groups: [],
    selectedGroup: null,
    tags: [],
    query: "",

    tabs: [],
    activeTab: null,
    dirtyTags: {},
    refStatus: {},
    history: [],
    historyAt: -1,
    quickOpen: false,
    recents: storedRecents(),
    reverseRefs: null,
    reverseRefsLoading: false,
    reverseRefsError: null,
    tagAudio: null,
    tagAudioLoading: false,
    tagAudioError: null,

    goBack() {
      const { history, historyAt } = get();
      if (historyAt <= 0) return;
      const entry = history[historyAt - 1];
      set({ historyAt: historyAt - 1 });
      navigatingHistory = true;
      // openTab's dedupe-or-reopen means a closed tab transparently comes
      // back, so history needs no bookkeeping about closures.
      void get()
        .openTab(entry.kind, entry.index, entry.label)
        .finally(() => {
          navigatingHistory = false;
        });
    },

    goForward() {
      const { history, historyAt } = get();
      if (historyAt >= history.length - 1) return;
      const entry = history[historyAt + 1];
      set({ historyAt: historyAt + 1 });
      navigatingHistory = true;
      void get()
        .openTab(entry.kind, entry.index, entry.label)
        .finally(() => {
          navigatingHistory = false;
        });
    },

    setQuickOpen(open) {
      set({ quickOpen: open });
    },

    async openRecent(r) {
      try {
        const hits = await api.resolveRefs([{ group: r.group, path: r.short }]);
        const hit = hits[0];
        if (!hit) {
          // A game update took it; the row quietly leaves the list.
          set((s) => {
            const recents = s.recents.filter(
              (x) => !(x.group === r.group && x.short === r.short),
            );
            try {
              localStorage.setItem(RECENTS_KEY, JSON.stringify(recents));
            } catch {
              // Nothing to do; it will be filtered again next time.
            }
            return { recents };
          });
          return;
        }
        await get().openTab("tag", hit.index, r.label, { group: hit.group, path: hit.short });
      } catch {
        // Leave the list as it is; opening simply did not happen.
      }
    },

    async loadReverseRefs() {
      const index = get().selectedTag;
      if (index === null) return;
      set({ reverseRefsLoading: true, reverseRefsError: null });
      try {
        const rows = await api.referencingTags(index);
        if (get().selectedTag === index) {
          set({ reverseRefs: rows, reverseRefsLoading: false });
        }
      } catch (e) {
        if (get().selectedTag === index) {
          set({ reverseRefsError: String(e), reverseRefsLoading: false });
        }
      }
    },

    async loadTagAudio() {
      const index = get().selectedTag;
      if (index === null) return;
      set({ tagAudioLoading: true, tagAudioError: null });
      try {
        const audio = await api.soundTagMedia(index);
        if (get().selectedTag === index) {
          set({ tagAudio: audio, tagAudioLoading: false });
        }
      } catch (e) {
        if (get().selectedTag === index) {
          set({ tagAudioError: String(e), tagAudioLoading: false });
        }
      }
    },

    async openTab(kind, index, label, ident) {
      const existing =
        kind === "ue_asset" || kind === "megalo" || kind === "level_studio"
          ? get().tabs.find(
              (t) =>
                t.kind === kind &&
                (ident?.path ? t.path === ident.path : t.label === label),
            )
          : get().tabs.find((t) => t.kind === kind && t.index === index);
      if (existing) {
        await get().activateTab(existing.id);
        return;
      }
      const tab: Tab = {
        id: nextTabId++,
        kind,
        index,
        label,
        group: ident?.group,
        path: ident?.path,
      };
      set((s) => ({ tabs: [...s.tabs, tab] }));
      await get().activateTab(tab.id);
    },

    async activateTab(id) {
      const tab = get().tabs.find((t) => t.id === id);
      if (!tab) return;
      set({ activeTab: id });
      // Every activation is a visit — opening, clicking a tab, following a
      // reference — so this one choke point maintains the whole trail. Going
      // back is re-activation too, hence the flag.
      if (!navigatingHistory) {
        set((s) => {
          const cur = s.history[s.historyAt];
          if (cur && cur.kind === tab.kind && cur.index === tab.index) return {};
          const history = [
            ...s.history.slice(0, s.historyAt + 1),
            { kind: tab.kind, index: tab.index, label: tab.label },
          ].slice(-HISTORY_MAX);
          return { history, historyAt: history.length - 1 };
        });
      }
      scheduleSaveSession();
      if (tab.kind === "tag") {
        // The recents list keys on identity, not index, so it survives game
        // updates; peek is the cheap way from an index to an identity.
        void api
          .peekTag(tab.index)
          .then((p) => {
            if (!p.short) return;
            // The same identity is what lets the tab itself survive a
            // relaunch; a caller that only knew a path gets the group filled
            // in and the path canonicalised.
            if (!tab.path || !tab.group) {
              set((s) => ({
                tabs: s.tabs.map((t) =>
                  t.id === id ? { ...t, group: p.group, path: p.short } : t,
                ),
              }));
              scheduleSaveSession();
            }
            set((s) => {
              const entry = { group: p.group, short: p.short, label: tab.label };
              const rest = s.recents.filter(
                (r) => !(r.group === entry.group && r.short === entry.short),
              );
              const recents = [entry, ...rest].slice(0, RECENTS_MAX);
              try {
                localStorage.setItem(RECENTS_KEY, JSON.stringify(recents));
              } catch {
                // Not persisting recents loses nothing but convenience.
              }
              return { recents };
            });
          })
          .catch(() => {});
      }
      if (tab.kind === "tag") {
        await loadTag(tab.index);
      } else if (tab.kind === "sound") {
        await loadSound(tab.index);
      } else if (tab.kind === "mesh") {
        // The mesh viewer loads its own payload; just mark the selection.
        set({
          selectedMesh: tab.index,
          selectedTag: null,
          selectedTexture: null,
          selectedSound: null,
        });
      } else if (tab.kind === "texture") {
        await loadTexture(tab.index);
      } else {
        set({
          selectedTag: null,
          selectedTexture: null,
          selectedSound: null,
          selectedMesh: null,
        });
      }
    },

    closeOtherTabs(id) {
      const { tabs, activeTab } = get();
      const keep = tabs.find((t) => t.id === id);
      if (!keep) return;
      for (const t of tabs) if (t.id !== id) dropTabUi(t.id);
      set({ tabs: [keep] });
      if (activeTab !== id) void get().activateTab(id);
      scheduleSaveSession();
    },

    closeTabsRight(id) {
      const { tabs, activeTab } = get();
      const at = tabs.findIndex((t) => t.id === id);
      if (at < 0) return;
      const closed = tabs.slice(at + 1);
      if (closed.length === 0) return;
      for (const t of closed) dropTabUi(t.id);
      set({ tabs: tabs.slice(0, at + 1) });
      if (closed.some((t) => t.id === activeTab)) void get().activateTab(id);
      scheduleSaveSession();
    },

    closeTab(id) {
      const { tabs, activeTab } = get();
      const at = tabs.findIndex((t) => t.id === id);
      if (at < 0) return;
      const next = tabs.filter((t) => t.id !== id);
      set({ tabs: next });
      dropTabUi(id);
      scheduleSaveSession();
      if (activeTab !== id) return;
      const neighbor = next[Math.min(at, next.length - 1)];
      if (neighbor) {
        void get().activateTab(neighbor.id);
      } else {
        set({
          activeTab: null,
          selectedTag: null,
          tag: null,
          tagLinks: [],
          refStatus: {},
          reverseRefs: null,
          reverseRefsLoading: false,
          reverseRefsError: null,
          tagAudio: null,
          tagAudioLoading: false,
          tagAudioError: null,
          selectedTexture: null,
          texture: null,
          textureError: null,
          selectedSound: null,
          sound: null,
          soundError: null,
          lastEdit: null,
          editError: null,
        });
      }
    },

    selectedTag: null,
    selectedMesh: null,
    tag: null,
    tagLoading: false,
    tagLinks: [],
    lastEdit: null,
    editError: null,

    // Off on every launch, on purpose: writing into another process is opted
    // into per session rather than inherited from the last one.
    live: null,
    liveOn: false,
    livePoking: false,
    liveNote: null,
    liveStale: null,
    liveLoaded: [],
    liveLoadedSet: new Set<number>(),
    liveScanning: false,

    viewMode: storedViewMode(),
    setViewMode(mode) {
      const special = mode === "form" || mode === "tree" ? undefined : mode;
      if (!special) localStorage.setItem(VIEW_KEY, mode);
      set((s) => ({
        ...(special ? {} : { viewMode: mode as FieldsView }),
        tabs: s.tabs.map((t) => (t.id === s.activeTab ? { ...t, view: special } : t)),
      }));
    },

    degrees: (() => {
      try {
        return localStorage.getItem(DEGREES_KEY) === "1";
      } catch {
        return false;
      }
    })(),
    expert: (() => {
      try {
        return localStorage.getItem(EXPERT_KEY) === "1";
      } catch {
        return false;
      }
    })(),
    async setExpert(on) {
      try {
        localStorage.setItem(EXPERT_KEY, on ? "1" : "0");
      } catch {
        // A browser without storage still gets the setting for the session.
      }
      set({ expert: on });
      await refreshActiveTag();
    },

    refreshTag: () => refreshActiveTag(),

    setDegrees(on) {
      try {
        localStorage.setItem(DEGREES_KEY, on ? "1" : "0");
      } catch {
        // A browser without storage still gets the setting for the session.
      }
      set({ degrees: on });
    },

    browse: "files",
    setBrowse(browse) {
      set({ browse });
      if (browse === "textures" && get().textures.length === 0) {
        void get().searchTextures("");
      }
      if (browse === "sounds" && get().sounds.length === 0) {
        void get().searchSounds("");
      }
      if (browse === "files" && get().entries.length === 0 && !get().fileQuery) {
        void get().openDir(get().dir);
      }
    },

    dir: "",
    entries: [],
    dirLoading: false,
    fileQuery: "",
    async openDir(path) {
      // Navigating leaves any search behind, the way a file dialog does.
      set({ dir: path, fileQuery: "", dirLoading: true });
      try {
        set({ entries: await api.listDir(path), dirLoading: false });
      } catch (e) {
        set({ error: String(e), dirLoading: false });
      }
    },
    async searchFiles(query) {
      set({ fileQuery: query });
      if (!query.trim()) {
        await get().openDir(get().dir);
        return;
      }
      set({ dirLoading: true });
      try {
        set({ entries: await api.searchFiles(query), dirLoading: false });
      } catch (e) {
        set({ error: String(e), dirLoading: false });
      }
    },
    textures: [],
    textureQuery: "",
    async searchTextures(query) {
      set({ textureQuery: query });
      try {
        set({ textures: await api.listTextures(query) });
      } catch (e) {
        set({ error: String(e) });
      }
    },
    selectedTexture: null,
    texture: null,
    textureLoading: false,
    textureError: null,
    async exportTexture(dest) {
      const index = get().selectedTexture;
      if (index === null) return null;
      try {
        return await api.exportTexture(index, dest);
      } catch (e) {
        set({ textureError: String(e) });
        return null;
      }
    },

    textureExport: null,
    async exportTextures(query, dest, format, mip) {
      if (get().textureExport?.running) return;
      const start = { running: true, done: 0, total: 0, dest, summary: null, error: null };
      set({ textureExport: start });
      const update = (patch: Partial<TextureExportState>) =>
        set({ textureExport: { ...(get().textureExport ?? start), ...patch } });
      let unlisten: (() => void) | null = null;
      try {
        if (isTauri) {
          unlisten = await listen<{ done: number; total: number }>("texture-export", (e) => {
            // Several threads report, so a lower count can arrive late.
            const done = Math.max(e.payload.done, get().textureExport?.done ?? 0);
            update({ done, total: e.payload.total });
          });
        }
        const summary = await api.exportTextures(query, dest, format, mip);
        update({ running: false, summary });
      } catch (e) {
        update({ running: false, error: String(e) });
      } finally {
        if (unlisten) unlisten();
      }
    },
    async cancelTextureExport() {
      await api.cancelTextureExport();
    },
    clearTextureExport() {
      if (!get().textureExport?.running) set({ textureExport: null });
    },

    async exportMesh(dest) {
      const index = get().selectedMesh;
      if (index === null) return null;
      try {
        return await api.exportMesh(index, dest);
      } catch (e) {
        set({ error: String(e) });
        return null;
      }
    },

    async exportLevel(dest, nanite, hlod) {
      const index = get().selectedTag;
      if (index === null) return null;
      try {
        return await api.exportLevel(index, dest, nanite, hlod);
      } catch (e) {
        set({ error: String(e) });
        return null;
      }
    },
    textureSwapping: false,
    swapReport: null,
    async swapTexture(image) {
      const index = get().selectedTexture;
      if (index === null) return;
      set({ textureSwapping: true, swapReport: null, textureError: null });
      try {
        const report = await api.swapTexture(index, image);
        // The cached view still holds the shipped image, so it has to go or
        // reopening the tab would show the texture as it was.
        textureCache.delete(index);
        const texture = await api.readTexture(index);
        textureCache.set(index, texture);
        if (get().selectedTexture === index) set({ texture, swapReport: report });
      } catch (e) {
        set({ textureError: String(e) });
      } finally {
        set({ textureSwapping: false });
        if (get().project) void get().refreshProject();
      }
    },
    async revertTexture() {
      const index = get().selectedTexture;
      if (index === null) return;
      set({ textureError: null });
      try {
        await api.revertTexture(index);
        textureCache.delete(index);
        const texture = await api.readTexture(index);
        textureCache.set(index, texture);
        if (get().selectedTexture === index) set({ texture, swapReport: null });
      } catch (e) {
        set({ textureError: String(e) });
      } finally {
        if (get().project) void get().refreshProject();
      }
    },
    scripts: null,
    scriptsLoading: false,
    scriptsError: null,
    scriptFile: null,

    /**
     * Load the open tag's script section.
     *
     * Only scenarios have one, and a scenario is the largest tag the game
     * ships, so this is on demand rather than part of `loadTag`.
     */
    async loadScripts() {
      const { tabs, activeTab } = get();
      const tab = tabs.find((t) => t.id === activeTab);
      if (!tab || tab.kind !== "tag") return;
      const index = tab.index;
      set({ scriptsLoading: true, scriptsError: null, scripts: null });
      try {
        const scripts = await api.readScripts(index);
        // The tab can change while a twelve-megabyte scenario is being read.
        const current = get().tabs.find((t) => t.id === get().activeTab);
        if (current?.index !== index) return;
        set({
          scripts,
          scriptsLoading: false,
          scriptFile: scripts.source_files[0]?.name ?? null,
        });
      } catch (e) {
        set({ scriptsError: String(e), scriptsLoading: false });
      }
    },

    setScriptFile(name) {
      set({ scriptFile: name });
    },

    scriptDrafts: {},
    scriptReport: null,
    scriptCompiling: false,
    scriptApplied: false,

    editScript(name, text) {
      set((s) => ({ scriptDrafts: { ...s.scriptDrafts, [name]: text } }));
    },

    discardScriptDrafts() {
      set({ scriptDrafts: {}, scriptReport: null });
    },

    /**
     * Compile what is on screen without recording anything.
     *
     * Sends every file, not just the edited one: a script may call one declared
     * in another file, so compiling a single file in isolation would report
     * every cross-file call as an unknown name.
     */
    async compileScripts() {
      const index = activeTagIndex(get());
      if (index === null) return;
      const files = scriptFilesFor(get());
      if (files.length === 0) return;
      set({ scriptCompiling: true });
      try {
        const report = await api.compileScripts(index, files);
        if (activeTagIndex(get()) === index) set({ scriptReport: report });
      } catch (e) {
        set({ scriptsError: String(e) });
      } finally {
        set({ scriptCompiling: false });
      }
    },

    async applyScripts() {
      const index = activeTagIndex(get());
      if (index === null) return false;
      const files = scriptFilesFor(get());
      set({ scriptCompiling: true, scriptsError: null });
      try {
        const report = await api.setScripts(index, files);
        set({ scriptReport: report });
        if (!report.ok) return false;
        // The drafts are now what the tag holds, so re-reading is what keeps
        // the outline and the decompiled view honest.
        set((s) => ({
          scriptDrafts: {},
          scriptApplied: true,
          dirtyTags: { ...s.dirtyTags, [index]: true },
        }));
        await get().loadScripts();
        await get().refreshProject();
        return true;
      } catch (e) {
        set({ scriptsError: String(e) });
        return false;
      } finally {
        set({ scriptCompiling: false });
      }
    },

    async revertScripts() {
      const index = activeTagIndex(get());
      if (index === null) return;
      try {
        await api.revertScripts(index);
        set({ scriptDrafts: {}, scriptReport: null, scriptApplied: false });
        await get().loadScripts();
        await get().refreshProject();
      } catch (e) {
        set({ scriptsError: String(e) });
      }
    },

    async exportScript(dest, name) {
      const { tabs, activeTab } = get();
      const tab = tabs.find((t) => t.id === activeTab);
      if (!tab || tab.kind !== "tag") return null;
      try {
        return await api.exportScript(tab.index, name, dest);
      } catch (e) {
        set({ scriptsError: String(e) });
        return null;
      }
    },

    sounds: [],
    soundQuery: "",
    soundsLoading: false,
    async searchSounds(query) {
      // The first listing also builds the Wwise name index, which reads every
      // cooked audio package and takes seconds — long enough that an empty
      // list reads as "no sounds" unless the wait is shown.
      set({ soundQuery: query, soundsLoading: true });
      try {
        set({ sounds: await api.listSounds(query) });
      } catch (e) {
        set({ error: String(e) });
      } finally {
        set({ soundsLoading: false });
      }
    },
    selectedSound: null,
    sound: null,
    soundLoading: false,
    soundError: null,
    async exportSound(dest) {
      const index = get().selectedSound;
      if (index === null) return null;
      try {
        return await api.exportSound(index, dest);
      } catch (e) {
        set({ soundError: String(e) });
        return null;
      }
    },

    async detect() {
      set({ status: "detecting", error: null });
      try {
        const found = await api.detectInstall();
        set({ paks: found.paks, oodle: found.oodle, note: found.note });
        // The DLL is optional; without one the backend uses its own decoder.
        if (found.paks) {
          await get().open(found.paks, found.oodle ?? "");
        } else {
          set({ status: "idle" });
        }
      } catch (e) {
        set({ status: "error", error: String(e) });
      }
    },

    changeInstall() {
      set({ status: "idle", error: null });
    },

    cancelChange() {
      // Only meaningful with something open behind the form; otherwise there
      // is nothing to go back to.
      if (get().opened) set({ status: "ready", error: null });
    },

    async open(paks, oodle) {
      set({ status: "opening", error: null });
      try {
        // The backend accepts anything that names the installation and
        // answers with the folder it actually opened, which is what the rest
        // of the UI should show.
        const opened = await api.openInstall(paks, oodle);
        paks = opened.paks;
        const groups = await api.listGroups();
        // `dirLoading` goes up with the shell so the file list shows its
        // spinner instead of "Empty." for the frame before the root arrives.
        set({
          status: "ready",
          groups,
          paks,
          oodle,
          note: null,
          opened: true,
          dirLoading: true,
        });
        // The asset tree is the default view, so it is ready on arrival.
        await get().openDir("");
      } catch (e) {
        set({ status: "error", error: String(e) });
        return;
      }
      // Resume the mod project from the last session, so closing the editor
      // never loses work. A failure shows in the mod panel, not as a wall.
      try {
        const dir = await api.lastProject();
        if (dir) await get().openProject(dir);
      } catch (e) {
        set({ projectError: String(e) });
      }
      // After the project, so the restored tab reads with edits applied and
      // the dirty markers can be seeded from the recipe.
      await restoreSession();
      void get().loadHub();
    },

    async selectGroup(group) {
      set({ selectedGroup: group, query: "", tags: [] });
      try {
        if (get().unreferencedOnly) {
          set({ unreferencedLoading: true });
          const tags = await api.unreferencedTags(group);
          if (get().selectedGroup === group) set({ tags, unreferencedLoading: false });
        } else {
          set({ tags: await api.listTags(group) });
        }
      } catch (e) {
        set({ error: String(e), unreferencedLoading: false });
      }
    },

    unreferencedOnly: false,
    unreferencedLoading: false,
    async setUnreferencedOnly(on) {
      set({ unreferencedOnly: on });
      const group = get().selectedGroup;
      if (group && !get().query.trim()) await get().selectGroup(group);
    },

    diff: null,
    diffLoading: false,
    async openDiff(a, b) {
      set({ diff: null, diffLoading: true });
      try {
        set({ diff: await api.diffTags(a, b), diffLoading: false });
      } catch (e) {
        set({ diffLoading: false, editError: String(e) });
      }
    },
    async openDiffEdits() {
      const index = get().selectedTag;
      if (index === null) return;
      set({ diff: null, diffLoading: true });
      try {
        set({ diff: await api.diffEdits(index), diffLoading: false });
      } catch (e) {
        set({ diffLoading: false, editError: String(e) });
      }
    },
    closeDiff() {
      set({ diff: null, diffLoading: false });
    },

    batchEditOpen: false,
    openBatchEdit() {
      set({ batchEditOpen: true });
    },
    closeBatchEdit() {
      set({ batchEditOpen: false });
    },
    async reloadOpenTag() {
      const idx = get().selectedTag;
      if (idx !== null) {
        try {
          set({ tag: await api.readTag(idx) });
        } catch {
          // ignore
        }
      }
      if (get().project) await get().refreshProject();
    },

    refTree: null,
    refTreeLoading: false,
    refTreeDepth: 2,
    refTreeIndex: null,
    async openRefTree(index) {
      set({ refTreeIndex: index });
      await get().loadRefTree(get().refTreeDepth);
    },
    async loadRefTree(depth) {
      const index = get().refTreeIndex;
      if (index === null) return;
      set({ refTree: null, refTreeLoading: true, refTreeDepth: depth });
      try {
        const tree = await api.referenceTree(index, depth);
        if (get().refTreeIndex === index) set({ refTree: tree, refTreeLoading: false });
      } catch (e) {
        set({ refTreeLoading: false, editError: String(e) });
      }
    },
    closeRefTree() {
      set({ refTree: null, refTreeLoading: false, refTreeIndex: null });
    },

    async search(query) {
      set({ query });
      if (!query.trim()) {
        const group = get().selectedGroup;
        set({ tags: group ? await api.listTags(group) : [] });
        return;
      }
      try {
        set({ tags: await api.searchTags(query) });
      } catch (e) {
        set({ error: String(e) });
      }
    },

    async refreshLive() {
      try {
        set({ live: await api.liveStatus() });
      } catch {
        // Not being able to see the game is a normal state, not an error worth
        // putting in front of the user.
        set({ live: null });
      }
    },

    setLiveOn(on) {
      set({ liveOn: on, liveNote: null, liveStale: null });
      if (on) {
        void get().refreshLive();
        // The level is one object-table read away; say it now rather than
        // after a scan the user may never run.
        void get().probeLive();
      }
    },

    async probeLive() {
      try {
        const r = await api.liveProbe();
        set({
          liveNote:
            (r.level ? `live: in ${r.level}` : "live: no level loaded") +
            ` · ${r.present} tags present (${r.secs.toFixed(1)}s, no scan)`,
        });
        void get().refreshLive();
      } catch {
        // No game, or a build whose engine globals did not resolve. Either
        // way the status line already says what is known, and the scan still
        // works without this.
      }
    },

    async setField(path, value) {
      const index = get().selectedTag;
      if (index === null) return false;
      try {
        const lastEdit = await api.setField(index, path, value);
        // Re-read so every view of the tag reflects the change, not just
        // this row.
        const tag = await readTagView(index);
        set((s) => ({
          lastEdit,
          editError: null,
          tag,
          dirtyTags: { ...s.dirtyTags, [index]: tag.edited.length > 0 },
        }));
        // A retyped reference gets its badge re-judged with everything else.
        void resolveTagRefs(index, tag);
        if (get().project) void get().refreshProject();
        // The project is the record of what the edit is; the poke only makes it
        // visible now. So it happens after the edit is safely recorded, and a
        // failure to reach the game never fails the edit.
        if (get().liveOn && index !== null) void get().pokeLive(index, path, value);
        return true;
      } catch (e) {
        set({ editError: String(e), lastEdit: null });
        return false;
      }
    },

    async editElements(path, op, element) {
      const index = get().selectedTag;
      if (index === null) return false;
      try {
        const lastEdit =
          op === "add"
            ? await api.addElement(index, path)
            : op === "insert"
              ? await api.insertElement(index, path, element ?? 0)
              : op === "remove"
                ? await api.removeElement(index, path, element ?? 0)
                : await api.duplicateElement(index, path, element ?? 0);
        const tag = await readTagView(index);
        set((s) => ({
          lastEdit,
          editError: null,
          tag,
          dirtyTags: { ...s.dirtyTags, [index]: tag.edited.length > 0 },
        }));
        if (get().project) void get().refreshProject();
        // No live poke: an element change resizes the tag, which cannot land
        // in a running game's heap. It reaches the game via a test install.
        return true;
      } catch (e) {
        set({ editError: String(e), lastEdit: null });
        return false;
      }
    },

    async censusLive() {
      if (get().liveScanning) return;
      set({ liveScanning: true, liveNote: "live: preparing tag fingerprints…" });
      // Progress arrives as events because the sweep runs for tens of seconds;
      // outside Tauri there is no event bridge and nothing to listen to.
      let unlisten: (() => void) | null = null;
      try {
        if (isTauri) {
          unlisten = await listen<CensusProgress>("live-census", (e) => {
            const p = e.payload;
            set({
              liveNote:
                p.phase === "objects"
                  ? "live: reading the engine's object table…"
                  : p.phase === "table"
                  ? "live: reading the simulation's tag table…"
                  : p.phase === "cache"
                  ? "live: reading the engine's loader cache…"
                  : p.phase === "prints"
                  ? "live: preparing tag fingerprints…"
                  : `live: scanning game memory · ${Math.round(
                      (p.done_mb / Math.max(1, p.total_mb)) * 100,
                    )}% of ${(p.total_mb / 1024).toFixed(1)} GB`,
            });
          });
        }
        const report = await api.liveCensus();
        set({
          liveScanning: false,
          liveLoaded: report.loaded,
          liveLoadedSet: new Set(report.loaded.map((t) => t.index)),
          liveNote:
            (report.method === "table"
              ? `live: ${report.located} loaded tags from the game's own tag table in ${report.secs.toFixed(1)}s`
              : `live: found ${report.located} loaded tags in ${report.secs.toFixed(0)}s`) +
            (report.cached ? ` · ${report.cached} straight from the engine's cache` : "") +
            (report.table_unmapped ? ` · ${report.table_unmapped} not in this installation` : "") +
            (report.level ? ` · in ${report.level}` : ""),
        });
        void get().refreshLive();
      } catch (e) {
        set({ liveScanning: false, liveNote: `live: ${String(e)}` });
      } finally {
        if (unlisten) unlisten();
      }
    },

    async pokeLive(index, path, value) {
      set({ livePoking: true, liveNote: null, liveStale: null });
      try {
        const poked = await api.livePoke(index, path, value);
        // The tag was re-read after the edit, so its tree is the one poked —
        // unless the user has already moved to another tab.
        const tag = get().selectedTag === index ? get().tag : null;
        const stale = tag ? staleLiveNote(nodeAtPath(tag.fields, path)) : null;
        set({
          livePoking: false,
          liveNote: poked.scanned
            ? `live: found the tag at ${poked.base} and set ${path}`
            : `live: set ${path}`,
          liveStale: stale ? `${path}: ${stale}` : null,
        });
        void get().refreshLive();
      } catch (e) {
        set({ livePoking: false, liveNote: `live: ${String(e)}` });
      }
    },

    async followReference(fourCc, path) {
      // The backend resolves exactly — four-CC or group name, backslashes,
      // authored case, the cooker's _Generated_ segment. A miss is a real
      // answer and gets said out loud, where the old fuzzy search shrugged.
      try {
        const hits = await api.resolveRefs([{ group: fourCc, path }]);
        const hit = hits[0];
        if (!hit) {
          set({ editError: `reference not found: ${fourCc.trim()} ${path}` });
          return false;
        }
        await get().openTab("tag", hit.index, tagLabel(hit), {
          group: hit.group,
          path: hit.short,
        });
        return true;
      } catch (e) {
        set({ editError: String(e) });
        return false;
      }
    },

    async revertField(path) {
      const index = get().selectedTag;
      if (index === null) return;
      await api.revertField(index, path);
      const tag = await readTagView(index);
      set((s) => ({
        tag,
        lastEdit: null,
        editError: null,
        dirtyTags: { ...s.dirtyTags, [index]: tag.edited.length > 0 },
      }));
      if (get().project) void get().refreshProject();
    },

    async revertTag() {
      const index = get().selectedTag;
      if (index === null) return;
      await api.revertTag(index);
      const tag = await readTagView(index);
      set((s) => ({
        tag,
        lastEdit: null,
        editError: null,
        dirtyTags: { ...s.dirtyTags, [index]: false },
      }));
      if (get().project) void get().refreshProject();
    },

    async undoEdit() {
      await stepHistory(api.undoEdit);
    },

    elementClipboard: null,
    async copyElement(path, element) {
      const index = get().selectedTag;
      if (index === null) return;
      try {
        const clip = await api.copyElement(index, path, element);
        set({ elementClipboard: clip, editError: null });
      } catch (e) {
        set({ editError: String(e) });
      }
    },

    async pasteElement(path, at) {
      const index = get().selectedTag;
      const clip = get().elementClipboard;
      if (index === null || !clip) return false;
      try {
        const report = await api.pasteElement(index, path, at, clip);
        await afterPaste(index, path, report);
        return true;
      } catch (e) {
        set({ editError: String(e), lastEdit: null });
        return false;
      }
    },

    async copyBlockTsv(path) {
      const index = get().selectedTag;
      if (index === null) return;
      try {
        await copyText(await api.copyBlockTsv(index, path));
        set({ editError: null });
      } catch (e) {
        set({ editError: String(e) });
      }
    },

    tsvPaste: null,
    openTsvPaste(path, label) {
      set({ tsvPaste: { path, label } });
    },
    closeTsvPaste() {
      set({ tsvPaste: null });
    },

    async pasteBlockTsv(tsv, replace) {
      const index = get().selectedTag;
      const target = get().tsvPaste;
      if (index === null || !target) return "no block to paste into";
      let report;
      try {
        report = await api.pasteBlockTsv(index, target.path, tsv, replace);
      } catch (e) {
        return String(e);
      }
      set({ tsvPaste: null });
      await afterPaste(index, target.path, report);
      return null;
    },

    async redoEdit() {
      await stepHistory(api.redoEdit);
    },

    async exportTag(dest) {
      const index = get().selectedTag;
      if (index === null) return null;
      try {
        const written = await api.exportTag(index, dest);
        set({ editError: null });
        return written;
      } catch (e) {
        set({ editError: String(e) });
        return null;
      }
    },

    project: null,
    projectError: null,
    projectBusy: null,
    exportResult: null,
    testResult: null,
    publishResult: null,
    hub: null,

    async refreshProject() {
      try {
        set({ project: await api.projectStatus() });
      } catch (e) {
        set({ projectError: String(e) });
      }
    },

    async newProject(dir, name, slug, version, summary) {
      try {
        const project = await api.projectNew(dir, name, slug, version, summary);
        set({
          project,
          projectError: null,
          exportResult: null,
          testResult: null,
          publishResult: null,
        });
        return true;
      } catch (e) {
        set({ projectError: String(e) });
        return false;
      }
    },

    async openProject(dir) {
      try {
        closeNewTagTabs();
        const project = await api.projectOpen(dir);
        set({
          project,
          projectError: null,
          exportResult: null,
          testResult: null,
          publishResult: null,
        });
        // Opening a project replaces the working edits, so every open tab
        // must reflect the recipe rather than whatever came before.
        await refreshActiveTag();
        return true;
      } catch (e) {
        set({ projectError: String(e) });
        return false;
      }
    },

    async closeProject() {
      try {
        closeNewTagTabs();
        await api.projectClose();
        set({
          project: null,
          projectError: null,
          exportResult: null,
          testResult: null,
          publishResult: null,
          dirtyTags: {},
        });
        await refreshActiveTag();
      } catch (e) {
        set({ projectError: String(e) });
      }
    },

    async saveProjectMeta(name, slug, version, summary) {
      try {
        const project = await api.projectSetMeta(name, slug, version, summary);
        set({ project, projectError: null });
        return true;
      } catch (e) {
        set({ projectError: String(e) });
        return false;
      }
    },

    async revertProjectEdit(group, tag, field) {
      try {
        await api.projectRevert(group, tag, field);
        set({ projectError: null });
        await get().refreshProject();
        await refreshActiveTag();
      } catch (e) {
        set({ projectError: String(e) });
      }
    },

    newTagFrom: null,
    openNewTag(from) {
      set({ newTagFrom: from });
    },
    closeNewTag() {
      set({ newTagFrom: null });
    },

    async createNewTag(path, assetReference) {
      const from = get().newTagFrom;
      if (!from) return "nothing to clone";
      let made;
      try {
        made = await api.projectNewTag(from.index, path, assetReference.trim() || null);
      } catch (e) {
        return String(e);
      }
      set({ newTagFrom: null, projectError: null });
      // The clone is a new row in whatever list showed its donor.
      refreshTagLists(made.group);
      if (get().project) await get().refreshProject();
      if (made.index !== null) {
        const label = `${made.tag.split("/").pop() ?? made.tag}.${made.group}`;
        await get().openTab("tag", made.index, label, { group: made.group, path: made.tag });
      }
      return null;
    },

    async cloneWithDeps(path, assetReference, depIndices, suffix) {
      const from = get().newTagFrom;
      if (!from) return { ok: false, error: "nothing to clone" };
      let rep;
      try {
        rep = await api.cloneTagWithDeps(
          from.index,
          path,
          assetReference.trim() || null,
          depIndices,
          suffix,
        );
      } catch (e) {
        return { ok: false, error: String(e) };
      }
      set({ newTagFrom: null, projectError: null });
      refreshTagLists(rep.root.group);
      for (const c of rep.created) refreshTagLists(c.group);
      if (get().project) await get().refreshProject();
      if (rep.root.index !== null) {
        const label = `${rep.root.tag.split("/").pop() ?? rep.root.tag}.${rep.root.group}`;
        await get().openTab("tag", rep.root.index, label, {
          group: rep.root.group,
          path: rep.root.tag,
        });
      }
      return {
        ok: true,
        created: rep.created.length + 1,
        repointed: rep.repointed_refs,
        warnings: rep.warnings,
      };
    },

    async removeNewTag(group, tag) {
      const gone = get().project?.new_tags.find((t) => t.group === group && t.tag === tag);
      try {
        await api.projectRemoveNewTag(group, tag);
      } catch (e) {
        set({ projectError: String(e) });
        return;
      }
      // Its document, if open, has nothing behind it any more.
      if (gone?.index != null) {
        for (const t of get().tabs.filter((t) => t.kind === "tag" && t.index === gone.index)) {
          get().closeTab(t.id);
        }
      }
      set({ projectError: null });
      refreshTagLists(group);
      await get().refreshProject();
    },

    allowUnknownStringIds: false,
    setAllowUnknownStringIds(allow) {
      set({ allowUnknownStringIds: allow });
    },

    async exportMod() {
      set({ projectBusy: "export", exportResult: null, projectError: null });
      try {
        set({ exportResult: await api.projectExport(get().allowUnknownStringIds) });
      } catch (e) {
        set({ projectError: String(e) });
      } finally {
        set({ projectBusy: null });
      }
    },

    async testMod() {
      set({ projectBusy: "test", testResult: null, projectError: null });
      try {
        set({ testResult: await api.projectTest(get().allowUnknownStringIds) });
      } catch (e) {
        set({ projectError: String(e) });
      } finally {
        set({ projectBusy: null });
        void get().refreshProject();
      }
    },

    async untestMod() {
      set({ projectBusy: "untest", projectError: null });
      try {
        await api.projectUntest();
        set({ testResult: null });
      } catch (e) {
        set({ projectError: String(e) });
      } finally {
        set({ projectBusy: null });
        void get().refreshProject();
      }
    },

    async publishMod(changelog) {
      set({ projectBusy: "publish", publishResult: null, projectError: null });
      try {
        set({ publishResult: await api.projectPublish(changelog) });
      } catch (e) {
        set({ projectError: String(e) });
      } finally {
        set({ projectBusy: null });
        // Publishing creates and registers the device key on first run.
        void get().loadSigning();
      }
    },

    signing: null,
    async loadSigning() {
      try {
        set({ signing: await api.signingStatus() });
      } catch {
        // The signing line simply stays empty.
      }
    },

    async loadHub() {
      try {
        set({ hub: await api.hubStatus() });
      } catch {
        // The hub row simply stays empty; publishing will report properly.
      }
      void get().loadSigning();
    },

    async setHubKey(key) {
      try {
        await api.hubSetKey(key);
        set({ hub: await api.hubStatus(), projectError: null });
        return true;
      } catch (e) {
        set({ projectError: String(e) });
        return false;
      }
    },

    link: null,

    async startHubLink() {
      let started: LinkStart;
      try {
        started = await api.hubLinkStart();
      } catch (e) {
        set({ projectError: String(e) });
        return null;
      }
      set({ link: { ...started, status: "pending" }, projectError: null });

      // Polling runs detached: the caller opens the browser and the panel
      // shows the code while this waits. Every step re-reads `link` and stops
      // if the code on screen is no longer this one, which is what makes
      // cancelling — or starting over — actually end the previous loop.
      const mine = () => get().link?.user_code === started.user_code;
      const deadline = Date.now() + started.expires_in * 1000;
      const wait = Math.max(1, started.interval) * 1000;
      void (async () => {
        while (mine()) {
          await new Promise((resolve) => setTimeout(resolve, wait));
          if (!mine()) return;
          try {
            const polled = await api.hubLinkPoll();
            if (polled.status === "approved") {
              set({ link: null });
              await get().loadHub();
              return;
            }
            if (polled.status !== "pending") {
              set({ link: { ...started, status: polled.status as "denied" | "expired" } });
              return;
            }
          } catch (e) {
            set({ link: null, projectError: String(e) });
            return;
          }
          // The hub expires the code on its own schedule; this only stops the
          // editor from polling a code it knows is dead.
          if (Date.now() > deadline) {
            set({ link: { ...started, status: "expired" } });
            return;
          }
        }
      })();

      return started;
    },

    cancelHubLink() {
      set({ link: null });
    },

    async unlinkHub() {
      try {
        await api.hubUnlink();
        set({ link: null, projectError: null });
        await get().loadHub();
      } catch (e) {
        set({ projectError: String(e) });
      }
    },
  };
});
