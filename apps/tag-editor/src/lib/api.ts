import { invoke } from "@tauri-apps/api/core";
import { isTauri, mockApi } from "./mock";

export type Install = {
  paks: string | null;
  oodle: string | null;
  note: string | null;
};

export type GroupSummary = {
  group: string;
  four_cc: string;
  count: number;
};

export type TagSummary = {
  index: number;
  group: string;
  path: string;
  short: string;
  size: number;
};

export type TextureFormat = "png" | "tif" | "dds";

/** What a bulk texture export came to. */
export type TextureExportSummary = {
  written: number;
  bytes: number;
  /** Assets listed among the textures that turned out to be something else. */
  other: number;
  /** Textures that could not be decoded, as [path, reason]. */
  skipped: [string, string][];
  cancelled: boolean;
};

export type NodeKind = "field" | "struct" | "block" | "element" | "array";

export type Reference = {
  group: string;
  path: string;
};

/** One reference to resolve: the group as four-CC or name, and the path. */
export type RefQuery = {
  group: string;
  path: string;
};

/** Where a resolved reference lands; null rows in the batch answer mean the
 *  reference does not exist in this installation. */
export type RefHit = {
  index: number;
  group: string;
  short: string;
  size: number;
};

/** What a reference points at, in enough detail to draw a preview card. */
export type TagPeek = {
  group: string;
  four_cc: string;
  short: string;
  chunk_size: number;
  /** Which card to draw. */
  preview: "model" | "texture" | "sound" | "summary";
  /** Texture catalog index, when `preview` is `texture`. */
  texture: number | null;
  /** Sound catalog index, when `preview` is `sound`. */
  sound: number | null;
};

export type NodeView = {
  kind: NodeKind;
  name: string;
  type: string;
  offset: number;
  size: number;
  /** Rendered value; empty when there is nothing to show. */
  value: string;
  reference: Reference | null;
  /** Every option an enum or bitfield can take, in declaration order. */
  options: string[];
  /** Which options are actually set on this field. */
  selected: string[];
  block: string | null;
  max_count: number | null;
  /** Elements this block really has; `children` may hold fewer. */
  count: number | null;
  /** The element index `children[0]` is: past zero when the read paged the
   *  block beyond its first elements. */
  first: number;
  /** For a plain block index field, the definition name of the block it
   *  indexes (`character_palette_block`). */
  index_target: string | null;
  /** Recomputed by the game when the tag loads (`runtime …`): read-only. */
  runtime: boolean;
  /** Runtime fields of the same element computed from this one. The running
   *  game reads those copies, so a live change here waits for a reload. */
  feeds: string[];
  children: NodeView[];
};

export type TagView = {
  path: string;
  group: string;
  four_cc: string;
  version: number;
  chunk_size: number;
  data_size: number;
  data_exact: boolean;
  /** Why the values could not be read, when they could not be. */
  error: string | null;
  node_count: number;
  /** Field paths with an unexported edit. */
  edited: string[];
  /** How much of this tag's editing can be undone or redone. */
  history: HistoryView;
  fields: NodeView[];
};

/** Depth of a tag's undo and redo stacks. */
export type HistoryView = { undo: number; redo: number };

/** One step of an element recipe: a field set to text, or an element op on a
 *  nested block. */
export type RecipeStep = { path: string; value: string; op: boolean };

/** One element copied out of a block, as the recipe that recreates it. */
export type ElementClip = {
  group: string;
  /** The block definition's name; a paste target must match. */
  block: string;
  /** Where it came from, for display. */
  source: string;
  fields: RecipeStep[];
  /** Fields that could not travel as text. */
  skipped: string[];
};

/** One field that differs between two tags. */
export type FieldDiffView = {
  path: string;
  patch_path: string;
  a: string | null;
  b: string | null;
  a_edit: string | null;
  b_edit: string | null;
  numeric: boolean;
};

export type DiffView = {
  group: string | null;
  a_index: number | null;
  b_index: number | null;
  a: string;
  b: string;
  fields: FieldDiffView[];
  /** Materialised fields the two sides agree on. */
  same: number;
  /** Set when a side did not decode. */
  error: string | null;
};

export type BatchFieldHit = {
  tag_index: number;
  tag_path: string;
  group: string;
  field_path: string;
  value: string;
  edit_value: string | null;
  field_kind: string;
  numeric: boolean;
};

export type BatchFieldEdit = {
  tag_index: number;
  field_path: string;
  new_value: string;
};

export type BatchEditFailure = {
  tag_index: number;
  field_path: string;
  error: string;
};

export type BatchEditReport = {
  applied: number;
  failed: BatchEditFailure[];
};

export type DepSummary = {
  index: number;
  group: string;
  four_cc: string;
  short_path: string;
};

export type CloneWithDepsReport = {
  root: NewTagView;
  created: NewTagView[];
  repointed_refs: number;
  warnings: string[];
};

/** One tag in a reference tree. */
export type RefNode = {
  index: number | null;
  group: string;
  path: string;
  cycle: boolean;
  truncated: boolean;
  children: RefNode[];
};

export type PasteReport = {
  element: number;
  elements: number;
  applied: number;
  unchanged: number;
  skipped: { path: string; reason: string }[];
};

export type ScriptSourceFile = {
  name: string;
  text: string;
  lines: number;
  bytes: number;
  flags: string[];
};

export type ScriptDecl = {
  name: string;
  kind: string;
  return_type: string;
  parameters: string[];
  file: string | null;
  line: number | null;
};

export type GlobalDecl = {
  name: string;
  value_type: string;
  initializer: string;
  file: string | null;
  line: number | null;
};

export type ScriptView = {
  path: string;
  source_files: ScriptSourceFile[];
  scripts: ScriptDecl[];
  globals: GlobalDecl[];
  references: string[];
  expressions: number;
  datum_slots: number;
  string_bytes: number;
  /** False when the tag shipped no source and the text shown is decompiled. */
  has_source: boolean;
  /** Whether the mod replaces this scenario's script. */
  edited: boolean;
};

export type ScriptDiagnostic = {
  line: number;
  message: string;
};

export type CompileReport = {
  ok: boolean;
  errors: ScriptDiagnostic[];
  warnings: ScriptDiagnostic[];
  scripts: number;
  globals: number;
  expressions: number;
  tag_bytes: number;
  original_bytes: number;
  /** Scripts the tag has that this source does not declare; rebuilding drops them. */
  dropped: string[];
};

export type VocabFunction = {
  opcode: number;
  name: string;
  return_type: string;
  parameters: string[];
  variadic: boolean;
  min_args: number;
  max_args: number;
  well_attested: boolean;
};

export type ScriptVocabulary = {
  build: string;
  value_types: string[];
  script_types: string[];
  functions: VocabFunction[];
};

export type DatumNode = {
  index: number;
  opcode: number;
  op_name: string;
  value_type: string;
  expr_type: string;
  flags: number;
  next: number | null;
  child: number | null;
  line: number;
  preview: string;
};

export type TextureSummary = {
  index: number;
  path: string;
  size: number;
};

export type TextureView = {
  path: string;
  width: number;
  height: number;
  format: string;
  /** The mip that was decoded; 0 unless the full size was too large to ship over IPC. */
  mip: number;
  num_mips: number;
  /** Data URI, ready for an img tag. */
  png: string;
  /** Why this format cannot be swapped, or null when Replace is available. */
  unsupported: string | null;
  /** Whether the open mod replaces this texture; png is then the replacement. */
  replaced: boolean;
};

/** What a swap did, reported once, when it is applied. */
export type SwapReport = {
  mips: number;
  changed: number;
  payload: number;
  /** Mean per-channel readback error out of 255. */
  error: number;
  /** The rewritten payload decoded again — what the game will show. */
  png: string;
};

export type SoundSummary = {
  index: number;
  path: string;
  /** Language folder, or null for audio shared across languages. */
  language: string | null;
  size: number;
  /** The Wwise event that plays this, when one claims it; Wwise names media numerically. */
  event: string | null;
};

/** One playable media file a sound tag's events reach. */
export type TagMediaHit = {
  /** Wwise media short ID. */
  id: number;
  /** Sound catalog index, when the media ships as a loose .wem. */
  sound: number | null;
  /** Sound catalog index of the bank carrying it, when embedded. */
  bank: number | null;
  /** Payload size in bytes, however it ships. */
  size: number | null;
  /** The event that reaches it, e.g. Play_WEP_SniperRifle_Ammo_Pickup. */
  event: string;
};

/** Everything a sound tag can play. */
export type TagAudio = {
  events: string[];
  media: TagMediaHit[];
};

/** A playable stream built from one .wem. */
export type SoundAudio = {
  /** Data URI, ready for an audio element. */
  src: string;
  /** How it was produced, e.g. which codebook library. */
  via: string;
  bytes: number;
};

/** One Wwise event that plays a media file. */
export type EventRef = {
  name: string;
  package: string;
  /** The authored .wav files the event draws from, as a set. */
  sources: string[];
};

/** What a `.wem` header says about its audio. */
export type WemInfo = {
  codec: string;
  format_tag: number;
  channels: number;
  sample_rate: number;
  avg_bytes_per_sec: number;
  /** Decoded length in samples per channel, when the header records it. */
  sample_count: number | null;
  duration_secs: number | null;
  data_size: number;
  chunks: string[];
};

export type SoundView = {
  path: string;
  language: string | null;
  size: number;
  /** Absent for a sound bank, or when the header could not be read. */
  info: WemInfo | null;
  error: string | null;
  /** Every Wwise event that plays this media. */
  events: EventRef[];
};

/** One collision BSP, triangulated. Vertices are local to the skeleton node
 *  the BSP attaches to. */
export type CollisionMesh = {
  region: string;
  permutation: string;
  /** Skeleton node index this piece attaches to, or -1. */
  node: number;
  /** xyz triplets. */
  positions: number[];
  /** Triangle list into `positions`. */
  indices: number[];
  /** One surface-flag word per triangle (bit 0 two sided, bit 1 invisible,
   *  bit 2 climbable, bit 3 breakable). */
  flags: number[];
};

export type SkeletonNode = {
  name: string;
  /** Parent node index, or -1 at the root. */
  parent: number;
  /** Rest-pose translation relative to the parent. */
  translation: [number, number, number];
  /** Rest-pose rotation relative to the parent, as i j k w. */
  rotation: [number, number, number, number];
};

export type ModelMarker = {
  node: number;
  translation: [number, number, number];
  rotation: [number, number, number, number];
};

export type MarkerGroup = {
  name: string;
  markers: ModelMarker[];
};

/** Everything the model viewer draws for one object. */
export type ModelGeometry = {
  /** Short path of the collision_model the meshes came from. */
  collision: string | null;
  /** Short path of the skeleton_model the nodes came from. */
  skeleton: string | null;
  meshes: CollisionMesh[];
  nodes: SkeletonNode[];
  marker_groups: MarkerGroup[];
};

/** One placed object in a scenario. */
export type ScenarioPlacement = {
  /** Element index within its block — the `[i]` of a patch path. */
  element: number;
  /** Palette index, or -1. */
  palette: number;
  /** Object-name index, or -1. */
  name: number;
  position: [number, number, number];
  /** Euler angles as stored, radians. */
  rotation: [number, number, number];
  scale: number;
};

export type ScenarioCategory = {
  /** Block name; also the patch-path prefix (`vehicles[3].object data.position`). */
  block: string;
  /** Catalog group of the palette's tags. */
  group: string;
  palette: string[];
  placements: ScenarioPlacement[];
};

export type ScenarioTriggerVolume = {
  name: string;
  position: [number, number, number];
  forward: [number, number, number];
  up: [number, number, number];
  extents: [number, number, number];
};

export type ScenarioSpawnPoint = {
  /** Index in the squad's `spawn points` block. */
  element: number;
  name: string;
  /** The designer cell the point belongs to, or -1. */
  cell: number;
  position: [number, number, number];
  /** Yaw and pitch, radians. */
  facing: [number, number];
  /** Per-point overrides of the cell's choices, as tag paths; "" when the
   *  point takes the cell's. */
  character: string;
  weapon: string;
  vehicle: string;
};

/** One weighted entry of a cell's character, weapon or equipment list. */
export type ScenarioCellChoice = {
  /** The palette entry's tag path; "" when the index points nowhere. */
  path: string;
  chance: number;
};

export type ScenarioSquadCell = {
  name: string;
  normal_count: number;
  /** `major upgrade`, as its option name. */
  upgrade: string;
  characters: ScenarioCellChoice[];
  weapons: ScenarioCellChoice[];
  secondary_weapons: ScenarioCellChoice[];
  equipment: ScenarioCellChoice[];
  /** The vehicle the cell's actors spawn in, or "". */
  vehicle: string;
};

export type ScenarioSquad = {
  /** Index in the scenario's `squads` block. */
  element: number;
  name: string;
  /** Designer cells: each spawns `normal_count` actors at its points. */
  cells: ScenarioSquadCell[];
  spawn_points: ScenarioSpawnPoint[];
};

export type ScenarioLayoutData = {
  bsps: string[];
  object_names: string[];
  categories: ScenarioCategory[];
  trigger_volumes: ScenarioTriggerVolume[];
  squads: ScenarioSquad[];
  player_starts: { position: [number, number, number]; facing: [number, number] }[];
};

/** One Unreal mesh an object's actor Blueprint binds, with the component
 *  transform that places it in actor space (Unreal centimetres, Rotator
 *  degrees). The tags ship no visuals; this is the chase through the BP. */
export type RenderMeshRef = {
  /** Mesh catalog index, for readMesh. */
  mesh: number;
  skeletal: boolean;
  /** Mesh package tail, for display. */
  label: string;
  location: [number, number, number];
  /** Unreal Rotator: pitch, yaw, roll in degrees. */
  rotation: [number, number, number];
  scale: [number, number, number];
  /** Rotation as a quaternion (i j k w, Unreal space); wins over `rotation`
   *  when present — rig pieces sit at bone rest poses. */
  quat: [number, number, number, number] | null;
  /** A stand-in from the MeshSynchronization data asset, drawn only when no
   *  non-fallback mesh is readable (characters bind Nanite placeholders in
   *  the Blueprint and pick their real body at runtime). */
  fallback: boolean;
};

/** A scenario resolved for drawing: layout plus catalog indices. */
export type ScenarioWorldView = {
  layout: ScenarioLayoutData;
  /** Catalog index per layout.bsps entry. */
  bsp_indices: (number | null)[];
  /** hlmt catalog index per palette entry, per category. */
  palette_models: (number | null)[][];
  /** Unreal render meshes per palette entry, per category; empty where the
   *  chase found none and the collision proxy stays. */
  palette_render: RenderMeshRef[][][];
};

/** One row of the virtual asset filesystem: a folder or an openable asset. */
export type DirEntry = {
  name: string;
  path: string;
  kind: "dir" | "tag" | "texture" | "sound" | "mesh";
  /** Catalog index, for files only. */
  index: number | null;
  size: number;
  /** Assets beneath a folder, at any depth. */
  children: number | null;
};

/** One section of a cooked mesh, indexing into its triangle list. */
export type MeshSection = {
  first_index: number;
  num_triangles: number;
  material: number;
};

export type MeshMaterial = {
  slot: string;
  /** Texture catalog index of the base colour, when the chain resolved. */
  texture: number | null;
  texture_path: string | null;
  material_path: string | null;
  /** Flat base colour (linear RGBA) from the material's vector parameters;
   *  the stand-in when no albedo texture resolves. */
  tint: [number, number, number, number] | null;
};

/** The JSON header of a `read_mesh` payload. */
/** What a level export came to. */
export type LevelExportSummary = {
  mission: string;
  cells: number;
  files: number;
  placements: number;
  instanced: number;
  bytes: number;
  skips: [string, number][];
  missing: [string, number][];
};

export type MeshHeader = {
  path: string;
  verts: number;
  tris: number;
  sections: MeshSection[];
  materials: MeshMaterial[];
  /** Which LOD the buffers are; 0 is full detail, higher is the Nanite
   *  fallback the cook kept. */
  lod: number;
  /** The geometry is the full-detail Nanite mesh, not a classic LOD. */
  nanite: boolean;
  skeletal: boolean;
};

/** One package a tag imports, resolved to something openable when possible. */
export type LinkedAsset = {
  package: string;
  kind: "tag" | "texture" | "asset";
  index: number | null;
  label: string;
};

export type EditResult = {
  path: string;
  type: string;
  before: string;
  after: string;
  /** Bytes of the file that changed; 0 when the value was already that. */
  changed_bytes: number;
};

export type ProjectMeta = {
  schema_version: number;
  name: string;
  slug: string;
  version: string;
  summary: string;
};

/** One edited field in the project change list. */
export type FieldChange = {
  field: string;
  /** The value the mod sets, as typed. */
  value: string;
  /** The shipped value, when the field still resolves. */
  before: string | null;
  /** The tag or field no longer resolves — usually a game update. */
  stale: boolean;
};

/** Every edit the project makes to one tag. */
export type TagChange = {
  group: string;
  tag: string;
  /** Catalog index in the open installation, when the tag still exists. */
  index: number | null;
  edits: FieldChange[];
};

/** One texture the project repaints. */
export type TextureChange = {
  path: string;
  /** Catalog index in the open installation, when the texture still exists. */
  index: number | null;
  /** Size of the replacement image the recipe holds. */
  bytes: number;
};

/** One tag the project adds, cloned from a shipped one. */
export type NewTagView = {
  group: string;
  tag: string;
  /** The shipped tag it was cloned from. */
  from: string;
  asset_reference: string | null;
  /** Catalog index in the open installation; null when the donor is gone. */
  index: number | null;
  /** How many of its fields the mod changes from the donor's. */
  edits: number;
};

export type SavedUeEdit = {
  package: string;
  export: number;
  path: string;
  value: string;
};

export type ProjectView = {
  root: string;
  meta: ProjectMeta;
  changes: TagChange[];
  textures: TextureChange[];
  new_tags: NewTagView[];
  ue_edits?: SavedUeEdit[];
  /** Files a test install left in the Paks folder. */
  test_files: string[];
};

export type ViewportRenderMode = "visuals" | "collision" | "hybrid" | "wireframe";
export type ViewportCameraMode = "orbit" | "fly" | "walk";
export type GizmoMode = "translate" | "rotate" | "scale";
export type GizmoAxis = "x" | "y" | "z";

export type LayerVisibility = {
  unreal_visuals: boolean;
  collision_bsp: boolean;
  invisible_surfaces: boolean;
  placements: boolean;
  spawn_points: boolean;
  player_starts: boolean;
  trigger_volumes: boolean;
  navmesh: boolean;
  live_entities: boolean;
  skeleton: boolean;
  markers: boolean;
  hidden_categories: string[];
};

export type PickTarget =
  | { kind: "none" }
  | { kind: "world" }
  | { kind: "gizmo_axis"; axis: GizmoAxis }
  | { kind: "placement"; category: number; element: number }
  | { kind: "spawn"; squad: number; point: number }
  | { kind: "live_entity"; index: number }
  | { kind: "trigger_volume"; index: number };

export type RayHit = {
  position: [number, number, number];
  normal: [number, number, number];
  distance: number;
  surface: number;
  material: number;
  flags: number;
  source: "world_shell" | "instanced_bsp" | "placement_proxy";
};

export type ScenarioOpenReport = {
  bsps: number;
  placements: number;
  spawns: number;
  triggers: number;
  player_starts: number;
  mission: string;
};

export type WorldCellInfo = {
  id: string;
  package: string;
  loaded: boolean;
};

export type CellsLoadReport = {
  loaded_cells: number;
  placements_added: number;
  missing_meshes: number;
};

export type StreamCellsReport = {
  loaded_cells: number;
  placements_added: number;
  total_loaded_cells: number;
  total_mission_cells: number;
};

export type AtmospherePatch = {
  sun_dir?: [number, number, number];
  sun_color?: [number, number, number];
  sun_intensity?: number;
  sky_zenith?: [number, number, number];
  sky_horizon?: [number, number, number];
  ground_color?: [number, number, number];
  fog_color?: [number, number, number];
  fog_density?: number;
  exposure?: number;
  bloom_intensity?: number;
  shadows_enabled?: boolean;
  bloom_enabled?: boolean;
  sky_enabled?: boolean;
  fog_enabled?: boolean;
};

export type NavmeshStats = {
  sectors: number;
  floors: number;
  steps: number;
  links: number;
  doors: number;
  seams: number;
  components: number;
  source: string;
};

export type CameraView = {
  mode: ViewportCameraMode;
  position: [number, number, number];
  forward: [number, number, number];
  speed: number;
};

export type GizmoTransformResult = {
  target: PickTarget;
  position: [number, number, number];
  rotation: [number, number, number];
  extents: [number, number, number] | null;
  forward: [number, number, number] | null;
  up: [number, number, number] | null;
};

export type LivePlayerView = {
  index: number;
  handle: number;
  unit_handle: number | null;
  team: number;
  position: [number, number, number] | null;
  forward: [number, number, number] | null;
  up: [number, number, number] | null;
  health: number | null;
};

export type LiveObjectView = {
  index: number;
  handle: number;
  kind: string;
  tag_path: string;
  position: [number, number, number];
  forward: [number, number, number];
  up: [number, number, number];
  velocity: [number, number, number];
  scale: number;
  health: number | null;
  parent: number | null;
  is_player: boolean;
};

export type DataArraySummary = {
  name: string;
  used: number;
  maximum: number;
  element_size: number;
  valid: boolean;
};

export type LiveWorldSnapshot = {
  running: boolean;
  pid: number | null;
  in_mission: boolean;
  error: string | null;
  players: LivePlayerView[];
  objects: LiveObjectView[];
  arrays: DataArraySummary[];
};

export type LiveViewportSync = {
  running: boolean;
  in_mission: boolean;
  entity_count: number;
  player_position: [number, number, number] | null;
  error: string | null;
};

export type AnimationClipInfo = {
  index: number;
  name: string;
  frames: number;
  nodes: number;
  fps: number;
  kind: number;
};

export type ModelAnimationsView = {
  jmad_index: number;
  jmad_path: string;
  node_count: number;
  clips: AnimationClipInfo[];
};

export type UeExportSummary = {
  index: number;
  name: string;
  class: string;
};

export type UePropertyRow = {
  path: string;
  kind: string;
  value: string;
  editable: boolean;
  edited: boolean;
};

export type UeAssetView = {
  package: string;
  exports: UeExportSummary[];
  selected_export: number;
  class_name: string;
  properties: UePropertyRow[];
};

export type MegaloTemplateInfo = {
  id: string;
  name: string;
  description: string;
};

export type MegaloDocument = {
  path: string | null;
  name: string;
  description: string;
  engine_category: number;
  score_to_win: number;
  round_time_minutes: number;
  rounds: number;
  teams_enabled: boolean;
  respawn_seconds: number;
  triggers_count: number;
  triggers: string[];
  strings: string[];
  raw_summary: string;
  valid_roundtrip: boolean;
  dump: string | null;
};

export type LevelJsonSummary = {
  path: string;
  name: string;
  canvas: string;
  placements: number;
  spawns: number;
  raw_json: string;
};

export type CacheMapSummary = {
  path: string;
  game: string;
  title: string;
  build: string;
  scenario_name: string;
  stager: string | null;
  tag_count: number;
  sample_tags: string[];
};

export type RadiosityResultView = {
  backend: string;
  elements: number;
  vertices: number;
  steps: number;
  residual: number;
  pages: number;
  page_previews: string[];
};

export type RadiosityPreviewReport = {
  channel: string;
  triangles: number;
  pages: number;
};

export type CacheGroupCount = { group: string; count: number };
export type CacheTagRow = {
  index: number;
  group: string;
  name: string;
  datum: number;
  size: number;
  shared: boolean;
};
export type CacheOpenView = {
  path: string;
  game: string;
  title: string;
  build: string;
  scenario_name: string;
  map_name: string;
  stager: string | null;
  can_preview_3d: boolean;
  can_stage: boolean;
  has_textures_dat: boolean;
  tag_count: number;
  groups: CacheGroupCount[];
  tags: CacheTagRow[];
};
export type H2BitmapSubmapInfo = {
  index: number;
  width: number;
  height: number;
  depth: number;
  kind: number;
  format: string;
  mipmaps: number;
};
export type H2TagDetail = {
  index: number;
  group: string;
  name: string;
  datum: number;
  size: number;
  resident_file: string;
  can_preview_3d: boolean;
  bitmaps: H2BitmapSubmapInfo[];
  bitmap_png: string | null;
  sound_codec: string | null;
  sound_rate: number | null;
  sound_channels: number | null;
  sound_audio_uri: string | null;
  hex_preview: string;
  note: string | null;
};
export type H2PreviewReport = {
  name: string;
  submeshes: number;
  triangles: number;
  textures: number;
  spawns: number;
};
export type H2StageReport = {
  output_dir: string;
  bsp_surfaces: number;
  instance_surfaces: number;
  instances: number;
  placements: number;
  notes: string[];
};

export type ViewportCameraCmd =
  | { op: "orbit"; dx: number; dy: number }
  | { op: "pan"; dx: number; dy: number }
  | { op: "zoom"; delta: number }
  | { op: "fly"; forward: number; right: number; up: number; boost: boolean; dt: number }
  | { op: "set_mode"; mode: ViewportCameraMode }
  | { op: "focus"; x: number; y: number; z: number }
  | { op: "focus_screen"; px: number; py: number; width: number; height: number }
  | { op: "look_from"; eye: [number, number, number]; dir: [number, number, number] }
  | { op: "frame_scene" };

export type ViewportGizmoCmd =
  | { op: "set_mode"; mode: GizmoMode }
  | { op: "hover"; axis: GizmoAxis | null }
  | { op: "begin"; axis: GizmoAxis; px: number; py: number; width: number; height: number }
  | { op: "update"; px: number; py: number; width: number; height: number }
  | { op: "end" }
  | {
      op: "set_selected_transform";
      position: [number, number, number];
      rotation: [number, number, number] | null;
      scale: number | null;
      extents?: [number, number, number] | null;
    };

export function decodeViewportFrame(buf: ArrayBuffer): {
  width: number;
  height: number;
  rgba: Uint8ClampedArray;
} {
  const view = new DataView(buf);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  const rgba = new Uint8ClampedArray(buf, 8, width * height * 4);
  return { width, height, rgba };
}

export type ExportView = {
  archive: string;
  size: number;
  containers: string[];
  chunk_count: number;
  resized: boolean;
  /** The archive carries an author signature from this device's key. */
  signed: boolean;
  signer_fingerprint: string | null;
  warnings: string[];
};

export type SigningStatus = {
  /** This device's key fingerprint; null until a key is first created. */
  fingerprint: string | null;
  /** Registered to the hub account; null when unknown (no key/API key). */
  registered: boolean | null;
  /** The label registration uses — the machine name. */
  label: string;
};

export type TestView = {
  files: string[];
  resized: boolean;
  warnings: string[];
};

/** One scanner finding, verbatim from the hub. */
export type Finding = {
  level: string;
  code: string;
  message: string;
};

export type PublishView = {
  slug: string;
  version: string;
  /** `published`, or `rejected` with the findings saying why. */
  status: string;
  findings: Finding[];
  url: string;
};

export type HubStatus = {
  base: string;
  has_key: boolean;
  /** Who the stored key belongs to, when the editor knows. */
  username: string | null;
};

/** A link waiting to be approved: what to show, and where to send them. */
export type LinkStart = {
  user_code: string;
  verification_url: string;
  /** Seconds between polls, as the hub asked. */
  interval: number;
  expires_in: number;
};

/** `pending`, `approved`, `denied` or `expired`. */
export type LinkPoll = {
  status: string;
  username: string | null;
};

/** Whether a game is running to push edits into, and what we know about it. */
export type LiveStatus = {
  running: boolean;
  pid: number | null;
  /** Tags whose address is already known, so an edit to them is instant. */
  located: number;
  /** The loaded scenario's short path — which level the player is in. Read
   *  from the engine's object table (exact) the moment live mode is armed, or
   *  from the census. */
  level: string | null;
  /** Tags with a live object per the engine's object table. A superset of
   *  the pokeable set — an object exists for nearly every tag whether or not
   *  its data is resident. */
  present: number;
};

/** One tag a census found loaded in the running game. */
export type LoadedTag = {
  index: number;
  group: string;
  short: string;
  /** Fraction of the data section verified byte-for-byte; well under 1.0 is
   *  normal, the engine rewrites much of a tag at load. */
  fraction: number;
};

/** What one census of the game's memory established. */
export type CensusReport = {
  located: number;
  level: string | null;
  ambiguous: number;
  scanned_mb: number;
  secs: number;
  loaded: LoadedTag[];
  /** Tags with a live object per the object table; null when the engine
   *  globals could not be resolved (the sweep still ran). */
  present: number | null;
  /** Tags whose buffer the engine's loader cache handed over directly —
   *  exact, found without the sweep. Null when the cache roots could not be
   *  found in this build. */
  cached: number | null;
  /** How the loaded set was established: read from the simulation's own tag
   *  table (exact, instant) or swept out of memory. */
  method: "table" | "sweep";
  /** With `table`: entries in the game's table no catalog tag matched. */
  table_unmapped: number | null;
};

/** What the engine's object table says, without a memory sweep. */
export type ProbeReport = {
  level: string | null;
  present: number;
  objects: number;
  secs: number;
};

/** Progress of a running census, as `live-census` events report it. */
export type CensusProgress = {
  phase: "objects" | "table" | "cache" | "prints" | "scan";
  done_mb: number;
  total_mb: number;
};

/** The result of pushing one field into the running game. */
export type Poked = {
  /** The field's bytes in the game before this write, as hex. */
  was: string;
  now: string;
  /** True when the tag had to be found first, which takes minutes. */
  scanned: boolean;
  base: string;
};

const tauriApi = {
  detectInstall: () => invoke<Install>("detect_install"),
  openInstall: (paks: string, oodle: string) =>
    invoke<{ groups: number; tags: number; paks: string }>("open_install", { paks, oodle }),
  listGroups: () => invoke<GroupSummary[]>("list_groups"),
  listTags: (group: string) => invoke<TagSummary[]>("list_tags", { group }),
  searchTags: (query: string) => invoke<TagSummary[]>("search_tags", { query }),
  /** `windows`: the selected element per block path, so a block past its
   *  first page is read from the page holding that element. */
  readTag: (index: number, expert = false, windows: Record<string, number> = {}) =>
    invoke<TagView>("read_tag", { index, expert, windows }),
  readModelGeometry: (index: number) =>
    invoke<ModelGeometry>("read_model_geometry", { index }),
  objectRenderModel: (index: number) =>
    invoke<RenderMeshRef[]>("object_render_model", { index }),
  readScenarioLayout: (index: number) =>
    invoke<ScenarioWorldView>("read_scenario_layout", { index }),
  readSbspWorld: (index: number) =>
    invoke<ArrayBuffer>("read_sbsp_world", { index }),
  readMesh: (index: number) => invoke<ArrayBuffer>("read_mesh", { index }),
  readTagBytes: (index: number, limit = 4096) =>
    invoke<number[]>("read_tag_bytes", { index, limit }),
  resolveRefs: (refs: RefQuery[]) =>
    invoke<(RefHit | null)[]>("resolve_refs", { refs }),
  peekTag: (index: number) => invoke<TagPeek>("peek_tag", { index }),
  referencingTags: (index: number) =>
    invoke<TagSummary[]>("referencing_tags", { index }),
  setField: (index: number, path: string, value: string) =>
    invoke<EditResult>("set_field", { index, path, value }),
  addElement: (index: number, path: string) =>
    invoke<EditResult>("add_element", { index, path }),
  removeElement: (index: number, path: string, element: number) =>
    invoke<EditResult>("remove_element", { index, path, element }),
  duplicateElement: (index: number, path: string, element: number) =>
    invoke<EditResult>("duplicate_element", { index, path, element }),
  insertElement: (index: number, path: string, at: number) =>
    invoke<EditResult>("insert_element", { index, path, at }),
  copyElement: (index: number, path: string, element: number) =>
    invoke<ElementClip>("copy_element", { index, path, element }),
  pasteElement: (index: number, path: string, at: number | null, clip: ElementClip) =>
    invoke<PasteReport>("paste_element", { index, path, at, clip }),
  copyBlockTsv: (index: number, path: string) =>
    invoke<string>("copy_block_tsv", { index, path }),
  pasteBlockTsv: (index: number, path: string, tsv: string, replace: boolean) =>
    invoke<PasteReport>("paste_block_tsv", { index, path, tsv, replace }),
  diffTags: (a: number, b: number) => invoke<DiffView>("diff_tags", { a, b }),
  diffEdits: (index: number) => invoke<DiffView>("diff_edits", { index }),
  batchSearchFields: (
    group: string,
    fieldPattern: string,
    valueFilter?: string | null,
    limit?: number,
  ) =>
    invoke<BatchFieldHit[]>("batch_search_fields", {
      group,
      field_pattern: fieldPattern,
      value_filter: valueFilter ?? null,
      limit: limit ?? 500,
    }),
  batchApplyFieldEdits: (edits: BatchFieldEdit[]) =>
    invoke<BatchEditReport>("batch_apply_field_edits", { edits }),
  tagDirectDependencies: (index: number) =>
    invoke<DepSummary[]>("tag_direct_dependencies", { index }),
  cloneTagWithDeps: (
    rootIndex: number,
    newRootPath: string,
    assetReference: string | null,
    depIndices: number[],
    suffix: string,
  ) =>
    invoke<CloneWithDepsReport>("clone_tag_with_deps", {
      root_index: rootIndex,
      new_root_path: newRootPath,
      asset_reference: assetReference,
      dep_indices: depIndices,
      suffix,
    }),
  referenceTree: (index: number, depth: number) =>
    invoke<RefNode>("reference_tree", { index, depth }),
  unreferencedTags: (group: string) =>
    invoke<TagSummary[]>("unreferenced_tags", { group }),
  liveStatus: () => invoke<LiveStatus>("live_status"),
  liveForget: () => invoke<void>("live_forget"),
  livePoke: (index: number, path: string, value: string) =>
    invoke<Poked>("live_poke", { index, path, value }),
  liveCensus: () => invoke<CensusReport>("live_census"),
  liveLoaded: () => invoke<LoadedTag[]>("live_loaded"),
  liveProbe: () => invoke<ProbeReport>("live_probe"),
  revertField: (index: number, path: string) =>
    invoke<number>("revert_field", { index, path }),
  revertTag: (index: number) => invoke<void>("revert_tag", { index }),
  undoEdit: (index: number) => invoke<HistoryView>("undo_edit", { index }),
  redoEdit: (index: number) => invoke<HistoryView>("redo_edit", { index }),
  exportTag: (index: number, dest: string) =>
    invoke<number>("export_tag", { index, dest }),
  listTextures: (query: string) =>
    invoke<TextureSummary[]>("list_textures", { query }),
  readTexture: (index: number) => invoke<TextureView>("read_texture", { index }),
  readTextureThumb: (index: number, maxDim = 256) =>
    invoke<TextureView>("read_texture_thumb", { index, maxDim }),
  readScripts: (index: number) => invoke<ScriptView>("read_scripts", { index }),
  scriptVocabulary: () => invoke<ScriptVocabulary>("script_vocabulary"),
  scriptDatums: (index: number, limit = 2000) =>
    invoke<DatumNode[]>("script_datums", { index, limit }),
  decompileScript: (index: number, name: string) =>
    invoke<string>("decompile_script", { index, name }),
  exportScript: (index: number, name: string, dest: string) =>
    invoke<number>("export_script", { index, name, dest }),
  compileScripts: (index: number, files: [string, string][]) =>
    invoke<CompileReport>("compile_scripts", { index, files }),
  setScripts: (index: number, files: [string, string][]) =>
    invoke<CompileReport>("set_scripts", { index, files }),
  revertScripts: (index: number) => invoke<void>("revert_scripts", { index }),
  exportMesh: (index: number, dest: string) =>
    invoke<number>("export_mesh", { index, dest }),
  exportLevel: (index: number, dest: string, nanite: boolean, hlod: boolean) =>
    invoke<LevelExportSummary>("export_level", { index, dest, nanite, hlod }),
  exportTexture: (index: number, dest: string) =>
    invoke<number>("export_texture", { index, dest }),
  countTextures: (query: string) => invoke<number>("count_textures", { query }),
  exportTextures: (query: string, dest: string, format: TextureFormat, mip: number) =>
    invoke<TextureExportSummary>("export_textures", { query, dest, format, mip }),
  cancelTextureExport: () => invoke<void>("cancel_texture_export"),
  swapTexture: (index: number, image: string) =>
    invoke<SwapReport>("swap_texture", { index, image }),
  revertTexture: (index: number) => invoke<void>("revert_texture", { index }),
  listSounds: (query: string) => invoke<SoundSummary[]>("list_sounds", { query }),
  playSound: (index: number) => invoke<SoundAudio>("play_sound", { index }),
  playBankMedia: (bank: number, media: number) =>
    invoke<SoundAudio>("play_bank_media", { bank, media }),
  soundTagMedia: (index: number) => invoke<TagAudio>("sound_tag_media", { index }),
  readSound: (index: number) => invoke<SoundView>("read_sound", { index }),
  exportSound: (index: number, dest: string) =>
    invoke<number>("export_sound", { index, dest }),
  tagLinks: (index: number) => invoke<LinkedAsset[]>("tag_links", { index }),
  listDir: (path: string) => invoke<DirEntry[]>("list_dir", { path }),
  searchFiles: (query: string) => invoke<DirEntry[]>("search_files", { query }),
  projectStatus: () => invoke<ProjectView | null>("project_status"),
  projectNew: (dir: string, name: string, slug: string, version: string, summary: string) =>
    invoke<ProjectView>("project_new", { dir, name, slug, version, summary }),
  projectOpen: (dir: string) => invoke<ProjectView>("project_open", { dir }),
  projectClose: () => invoke<void>("project_close"),
  projectSetMeta: (name: string, slug: string, version: string, summary: string) =>
    invoke<ProjectView>("project_set_meta", { name, slug, version, summary }),
  projectRevert: (group: string, tag: string, field: string | null) =>
    invoke<void>("project_revert", { group, tag, field }),
  projectNewTag: (from: number, path: string, assetReference: string | null) =>
    invoke<NewTagView>("project_new_tag", { from, path, assetReference }),
  projectRemoveNewTag: (group: string, tag: string) =>
    invoke<void>("project_remove_new_tag", { group, tag }),
  lastProject: () => invoke<string | null>("last_project"),
  projectExport: (allowUnknownStringIds: boolean) =>
    invoke<ExportView>("project_export", { allowUnknownStringIds }),
  projectTest: (allowUnknownStringIds: boolean) =>
    invoke<TestView>("project_test", { allowUnknownStringIds }),
  projectUntest: () => invoke<number>("project_untest"),
  projectPublish: (changelog: string) =>
    invoke<PublishView>("project_publish", { changelog }),
  hubStatus: () => invoke<HubStatus>("hub_status"),
  hubSetKey: (key: string) => invoke<void>("hub_set_key", { key }),
  hubLinkStart: () => invoke<LinkStart>("hub_link_start"),
  hubLinkPoll: () => invoke<LinkPoll>("hub_link_poll"),
  hubUnlink: () => invoke<void>("hub_unlink"),
  signingStatus: () => invoke<SigningStatus>("signing_status"),

  // Sapien `blam-viewport` 3D renderer commands
  viewportOpenScenario: (id: string, index: number) =>
    invoke<ScenarioOpenReport>("viewport_open_scenario", { id, index }),
  viewportListCells: (id: string, index: number) =>
    invoke<WorldCellInfo[]>("viewport_list_cells", { id, index }),
  viewportLoadCells: (id: string, packages: string[]) =>
    invoke<CellsLoadReport>("viewport_load_cells", { id, packages }),
  viewportStreamAroundCamera: (id: string, radiusWu?: number, maxCells?: number) =>
    invoke<StreamCellsReport>("viewport_stream_around_camera", {
      id,
      radius_wu: radiusWu,
      max_cells: maxCells,
    }),
  viewportUnloadCell: (id: string, cellId: string) =>
    invoke<void>("viewport_unload_cell", { id, cellId }),
  viewportLoadNavmesh: (id: string, scenarioIndex: number) =>
    invoke<NavmeshStats>("viewport_load_navmesh", { id, scenarioIndex }),
  viewportOpenModel: (id: string, index: number, nanite?: boolean) =>
    invoke<void>("viewport_open_model", { id, index, nanite }),
  viewportOpenMesh: (id: string, meshIndex: number, nanite?: boolean) =>
    invoke<void>("viewport_open_mesh", { id, meshIndex, nanite }),
  viewportRender: (id: string, width: number, height: number) =>
    invoke<ArrayBuffer>("viewport_render", { id, width, height }),
  viewportCameraInput: (id: string, cmd: ViewportCameraCmd) =>
    invoke<CameraView>("viewport_camera_input", { id, cmd }),
  viewportPick: (id: string, px: number, py: number, width: number, height: number) =>
    invoke<PickTarget>("viewport_pick", { id, px, py, width, height }),
  viewportGizmo: (id: string, cmd: ViewportGizmoCmd) =>
    invoke<GizmoTransformResult | null>("viewport_gizmo", { id, cmd }),
  viewportSetOptions: (
    id: string,
    patch: {
      render_mode?: ViewportRenderMode;
      textured?: boolean;
      layers?: LayerVisibility;
      atmosphere?: AtmospherePatch;
    },
  ) => invoke<void>("viewport_set_options", { id, patch }),
  viewportRaycastScreen: (
    id: string,
    px: number,
    py: number,
    width: number,
    height: number,
    includeInvisible = false,
  ) =>
    invoke<RayHit | null>("viewport_raycast_screen", {
      id,
      px,
      py,
      width,
      height,
      includeInvisible,
    }),
  viewportRaycastSegment: (
    id: string,
    origin: [number, number, number],
    target: [number, number, number],
    includeInvisible = false,
  ) =>
    invoke<RayHit | null>("viewport_raycast_segment", {
      id,
      origin,
      target,
      includeInvisible,
    }),
  viewportSnapSelectedToFloor: (id: string) =>
    invoke<GizmoTransformResult | null>("viewport_snap_selected_to_floor", { id }),
  viewportScreenshot: (id: string, dest: string, width: number, height: number) =>
    invoke<void>("viewport_screenshot", { id, dest, width, height }),
  viewportClose: (id: string) => invoke<void>("viewport_close", { id }),

  // Live Simulation "God View"
  liveWorldSnapshot: (includeArrays = false) =>
    invoke<LiveWorldSnapshot>("live_world_snapshot", { includeArrays }),
  livePushToViewport: (viewportId: string) =>
    invoke<LiveViewportSync>("live_push_to_viewport", { viewportId }),
  liveSyncCamera: (viewportId: string, playerIndex = 0) =>
    invoke<[number, number, number]>("live_sync_camera", { viewportId, playerIndex }),
  livePlayerPose: (playerIndex = 0) =>
    invoke<LivePlayerView>("live_player_pose", { playerIndex }),
  liveTeleportPlayer: (playerIndex: number | null, position: [number, number, number]) =>
    invoke<string>("live_teleport_player", { player_index: playerIndex, position }),
  liveMoveObject: (objectHandle: number, position: [number, number, number]) =>
    invoke<string>("live_move_object", { object_handle: objectHandle, position }),

  // `blam-jmad` Model Animations
  modelAnimations: (index: number) =>
    invoke<ModelAnimationsView | null>("model_animations", { index }),
  viewportLoadAnimation: (viewportId: string, jmadIndex: number, clipIndex: number) =>
    invoke<AnimationClipInfo>("viewport_load_animation", {
      viewportId,
      jmadIndex,
      clipIndex,
    }),
  viewportSetAnimationFrame: (viewportId: string, frame: number) =>
    invoke<number>("viewport_set_animation_frame", { viewportId, frame }),

  // Cooked Unreal Assets (`ue-asset::edit`)
  ueListPackages: (query: string) => invoke<string[]>("ue_list_packages", { query }),
  ueReadAsset: (packageName: string, exportIdx?: number) =>
    invoke<UeAssetView>("ue_read_asset", { package: packageName, export: exportIdx ?? null }),
  ueSetProperty: (packageName: string, exportIdx: number, path: string, value: string) =>
    invoke<UeAssetView>("ue_set_property", {
      package: packageName,
      export: exportIdx,
      path,
      value,
    }),
  ueRevertProperty: (packageName: string, exportIdx: number, path: string) =>
    invoke<UeAssetView>("ue_revert_property", { package: packageName, export: exportIdx, path }),
  ueRevertAsset: (packageName: string) =>
    invoke<void>("ue_revert_asset", { package: packageName }),

  // Megalo Gametypes (`blam-megalo`)
  megaloListTemplates: () => invoke<MegaloTemplateInfo[]>("megalo_list_templates"),
  megaloOpen: (path: string) => invoke<MegaloDocument>("megalo_open", { path }),
  megaloCreateTemplate: (templateId: string) =>
    invoke<MegaloDocument>("megalo_create_template", { templateId }),
  megaloSave: (args: {
    dest: string;
    templateId: string;
    sourcePath?: string | null;
    name: string;
    description: string;
    scoreToWin: number;
    roundTimeMinutes: number;
    rounds: number;
    teamsEnabled: boolean;
  }) => invoke<MegaloDocument>("megalo_save", args),

  // Level Studio, Classic `.map` Inspector (`blam-cache`) & Lightmap Radiosity (`blam-radiosity`)
  levelJsonOpen: (path: string) => invoke<LevelJsonSummary>("level_json_open", { path }),
  levelJsonSave: (path: string, rawJson: string) =>
    invoke<LevelJsonSummary>("level_json_save", { path, rawJson }),
  viewportOpenLevelJson: (viewportId: string, path: string) =>
    invoke<LevelJsonSummary>("viewport_open_level_json", { viewportId, path }),
  cacheInspectMap: (path: string) => invoke<CacheMapSummary>("cache_inspect_map", { path }),
  radiosityCheckGpu: () => invoke<string>("radiosity_check_gpu"),
  radiositySolve: (stagingDir: string, scene: string, scale: number, useGpu: boolean) =>
    invoke<RadiosityResultView>("radiosity_solve", { stagingDir, scene, scale, useGpu }),
  viewportOpenRadiosityPreview: (id: string, channel: string) =>
    invoke<RadiosityPreviewReport>("viewport_open_radiosity_preview", { id, channel }),
  radiosityPreviewStaging: (id: string, stagingDir: string) =>
    invoke<RadiosityPreviewReport>("radiosity_preview_staging", { id, stagingDir }),
  cacheOpenMap: (path: string) => invoke<CacheOpenView>("cache_open_map", { path }),
  cacheInspectH2Tag: (mapPath: string, tagIndex: number, subIndex?: number | null) =>
    invoke<H2TagDetail>("cache_inspect_h2_tag", {
      map_path: mapPath,
      tag_index: tagIndex,
      sub_index: subIndex ?? null,
    }),
  cachePreviewH23d: (viewportId: string, mapPath: string, tagIndex?: number | null) =>
    invoke<H2PreviewReport>("cache_preview_h2_3d", {
      viewport_id: viewportId,
      map_path: mapPath,
      tag_index: tagIndex ?? null,
    }),
  cacheStageH2Map: (mapPath: string, outputDir: string) =>
    invoke<H2StageReport>("cache_stage_h2_map", {
      map_path: mapPath,
      output_dir: outputDir,
    }),
};

export type Api = typeof tauriApi;

/**
 * Outside Tauri (plain `vite dev`) the IPC bridge does not exist, so a mock
 * with sample data stands in and the interface can be reviewed in a browser.
 */
export const api: Api = isTauri ? tauriApi : (mockApi as unknown as Api);
