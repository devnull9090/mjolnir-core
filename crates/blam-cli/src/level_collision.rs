//! `mjolnir level collision` — a classic CE collision BSP, staged by halo2ue,
//! into a canvas structure BSP the simulation walks on, in one step.
//!
//! The canvas BSP is read from the game's own containers (never a mod's), the
//! terrain is put into a host definition and the broadphase above it is
//! recompiled ([`blam_sbsp::convert`]), and a transform file records where
//! the terrain went so the level generator and the mesh step place
//! everything else with the same numbers.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::Args;

use crate::index;
use crate::Source;
use blam_sbsp::convert::{self, Host, Options, Park, ShellOptions};
use blam_tag::TagFile;

/// A canvas BSP a terrain can be hosted in: the scenario, the BSP tag's leaf
/// name, the BSP's index in that scenario, the host slots, and the anchor the
/// terrain is centred on.
struct Canvas {
    scenario: &'static str,
    bsp_tag: &'static str,
    bsp_index: usize,
    host: Host,
    anchor: [f32; 3],
    /// A shipped shell with exactly one kd supernode, whose root companion
    /// tables go with the pass-through supernode.
    kd_template: &'static str,
}

/// B40's start BSP is the only host proven in game (2026-09-09).
const CANVASES: &[Canvas] = &[Canvas {
    scenario: "B40",
    bsp_tag: "BSP_01_1_Start",
    bsp_index: 8,
    host: Host::B40_START,
    anchor: convert::B40_START_ANCHOR,
    kd_template: "BSP_03_1_Chasm_old",
}];

#[derive(Args)]
pub struct CollisionArgs {
    /// The staged CE collision BSP: halo2ue's `collision_<N>.json` (its
    /// `.bin` sits beside it).
    pub collision: PathBuf,
    #[command(flatten)]
    pub src: Source,
    /// Where to write the converted scenario_structure_bsp tag file. Pass it
    /// to `level bake --standalone CODE --bsp INDEX=<this>`.
    #[arg(long)]
    pub out: PathBuf,
    /// Where to write the transform (JSON). Defaults to `<out>.transform.json`.
    #[arg(long)]
    pub transform: Option<PathBuf>,
    /// With --own-bsp: write actual scenery instance/source surface ranges,
    /// bounds and input/output hashes for offline seam acceptance probes.
    #[arg(long, requires = "own_bsp")]
    pub receipt: Option<PathBuf>,
    /// The canvas scenario hosting the terrain.
    #[arg(long, default_value = "B40")]
    pub canvas: String,
    /// Move the terrain by this CE-to-canvas offset instead of centring it
    /// on the canvas anchor.
    #[arg(long, num_args = 3, value_names = ["DX", "DY", "DZ"], allow_hyphen_values = true)]
    pub delta: Option<Vec<f32>>,
    /// Centre the terrain's footprint on this canvas point instead of the
    /// canvas's own anchor; its lowest point goes to Z.
    #[arg(long, num_args = 3, value_names = ["X", "Y", "Z"], allow_hyphen_values = true, conflicts_with = "delta")]
    pub anchor: Option<Vec<f32>>,
    /// Park exactly these canvas instances (comma separated) instead of every
    /// instance under the terrain's footprint.
    #[arg(long, value_delimiter = ',', conflicts_with_all = ["park_margin", "no_park"])]
    pub park: Option<Vec<usize>>,
    /// Grow the footprint used to pick instances to park by this many wu.
    #[arg(long, default_value_t = 2.0)]
    pub park_margin: f32,
    /// Leave every canvas instance where it is.
    #[arg(long)]
    pub no_park: bool,
    /// Where parked instances go.
    #[arg(long, default_value_t = -500.0, allow_hyphen_values = true)]
    pub park_z: f32,
    /// Leave the canvas's world shell alone. Its inside/outside test then
    /// decides whether the terrain is in the world at all, which holds only
    /// where the terrain overlaps the canvas's own playable space.
    #[arg(long)]
    pub keep_canvas_shell: bool,
    /// Build a BSP that is only the CE map: its collision in the world shell
    /// of a one-supernode donor (the canvas's small kd template BSP), the
    /// donor's instances parked, and the static Havok body listing exactly
    /// the CE surfaces. Nothing of the canvas mission's geometry is used, so
    /// the map keeps its own coordinates.
    #[arg(long, conflicts_with_all = ["keep_canvas_shell", "anchor", "park"])]
    pub own_bsp: bool,
    /// With `--own-bsp`: raise the map this many wu. The map keeps its CE
    /// coordinates by default; the generated level loads only its own BSP
    /// (`blam.active_bsps`), so no canvas BSP claims its space. Keep it inside
    /// the canvas level's overall extent: lifted 800 wu above B40, Havok
    /// flung vehicles hundreds of wu and nothing held.
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    pub lift: f32,
    /// With `--own-bsp`: build the BSP for this index in the baked scenario
    /// instead of the canvas slot it is cloned into. `0` goes with the bake's
    /// `blam.single_bsp`, which leaves the map's BSP the scenario's only one.
    #[arg(long, requires = "own_bsp")]
    pub bsp_index: Option<u8>,
    /// Break Halo 2's glass by whole sheets, not by its numbered shards: for
    /// a map whose meshes were already split that way, as a break has to
    /// clear exactly what the level file hides for it.
    #[arg(long)]
    pub whole_glass: bool,
}

/// What `level collision` wrote, for the steps that place things on top.
#[derive(serde::Serialize)]
struct Transform {
    /// Added to every CE world coordinate to reach canvas world space.
    delta: [f32; 3],
    canvas: String,
    bsp_tag: String,
    /// The canvas scenario's index for this BSP: `level bake --bsp INDEX=`.
    bsp_index: usize,
    /// The index the BSP is built for in the baked scenario: `bsp_index`,
    /// or 0 for a scenario trimmed to this BSP alone (`blam.single_bsp`).
    scenario_bsp_index: usize,
    /// The terrain's box in canvas world space: `blam.world_bounds`.
    world_bounds: Bounds,
    host: HostOut,
    parked: Vec<usize>,
    /// The BSP is the CE map alone (`--own-bsp`): its world box is the
    /// terrain's, not grown to cover the canvas BSP's.
    own_bsp: bool,
}

#[derive(serde::Serialize)]
struct Bounds {
    min: [f32; 3],
    max: [f32; 3],
}

#[derive(serde::Serialize)]
struct HostOut {
    definition: usize,
    instance: usize,
    group: usize,
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

/// split_standalone preserves source order and count, even when its 16-bit
/// reference limit shortens a piece. Any later shed pieces are deliberately
/// unassigned: their source surfaces need not be contiguous.
fn source_tail_ranges(counts: &[usize], first: usize, total: usize) -> Result<Vec<Option<[usize; 2]>>> {
    let mut cursor = first;
    let mut ranges = Vec::with_capacity(counts.len());
    for &count in counts {
        if cursor < total {
            let end = cursor.checked_add(count).context("surface count overflow")?;
            anyhow::ensure!(count > 0 && end <= total, "piece crosses the source-tail boundary");
            ranges.push(Some([cursor, end]));
            cursor = end;
        } else {
            ranges.push(None);
        }
    }
    anyhow::ensure!(cursor == total, "pieces do not cover the source tail");
    Ok(ranges)
}

#[derive(Args)]
pub struct MachineCollisionArgs {
    /// The staged collision BSP (`mjolnir cache stage`'s
    /// `collision/<part>.bsp.json`, its `.bin` beside it), in the part's own
    /// space. Omitted with `--plan`.
    #[arg(required_unless_present = "plan", conflicts_with = "plan")]
    pub collision: Option<PathBuf>,
    /// A model of several regions, as JSON (see [`CollisionPlan`]): a CE
    /// vehicle on a Warthog.
    #[arg(long)]
    pub plan: Option<PathBuf>,
    #[command(flatten)]
    pub src: Source,
    /// Substring of the shipped collision model to clone (its regions,
    /// nodes and Havok shape layout).
    #[arg(long, default_value = "elevator_a/elevator_a_b40")]
    pub donor: String,
    /// Where to write the tag payload, for `mjolnir new-tag --payload`.
    #[arg(long)]
    pub out: PathBuf,
}

/// `--plan`: which staged BSPs go into which of the donor's regions.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollisionPlan {
    pub parts: Vec<PlannedPart>,
    /// Empty every region the plan does not name.
    #[serde(default)]
    pub blank_others: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedPart {
    pub region: usize,
    /// The staged BSP; a relative path is taken from the plan's folder.
    pub bsp: PathBuf,
    /// Added to the BSP before it is packed, in world units.
    #[serde(default)]
    pub offset: [f32; 3],
    /// The node to hang it from, when not the donor's.
    #[serde(default)]
    pub node: Option<i16>,
    /// The material every surface is charged to; material 0 without one.
    #[serde(default)]
    pub material: Option<i16>,
}

fn load_part(part: &PlannedPart, folder: &Path) -> Result<convert::CollisionPart> {
    let path = folder.join(&part.bsp);
    let mut collision = blam_sbsp::ce::load(&path)
        .map_err(|e| anyhow::anyhow!("{e}"))
        .with_context(|| format!("reading {}", path.display()))?
        .collision;
    blam_sbsp::pack16::translate(&mut collision, part.offset);
    Ok(convert::CollisionPart {
        region: part.region,
        node: part.node,
        material: part.material,
        collision,
    })
}

/// `level machine-collision`: a machine part's collision model, or a plan's.
pub fn run_machine(a: MachineCollisionArgs) -> Result<()> {
    let (parts, blank_others) = match (&a.plan, &a.collision) {
        (Some(plan), _) => {
            let text = std::fs::read_to_string(plan)
                .with_context(|| format!("reading {}", plan.display()))?;
            let parsed: CollisionPlan = serde_json::from_str(&text)
                .with_context(|| format!("reading {}", plan.display()))?;
            let folder = plan.parent().unwrap_or(Path::new("."));
            let parts = parsed
                .parts
                .iter()
                .map(|p| load_part(p, folder))
                .collect::<Result<Vec<_>>>()?;
            (parts, parsed.blank_others)
        }
        (None, Some(bsp)) => {
            let staged = blam_sbsp::ce::load(bsp)
                .map_err(|e| anyhow::anyhow!("{e}"))
                .with_context(|| format!("reading {}", bsp.display()))?;
            let part = convert::CollisionPart {
                region: 0,
                node: None,
                material: None,
                collision: staged.collision,
            };
            (vec![part], false)
        }
        (None, None) => bail!("name a staged BSP or a --plan"),
    };
    let idx = index::build(&a.src.paks)?;
    let by_group = idx.by_group();
    let entry = by_group
        .get("collision_model")
        .and_then(|es| index::find_path(es, &a.donor))
        .with_context(|| format!("no collision model matching {:?}", a.donor))?;
    let donor = idx.read(entry, None, &a.src.oodle_roots())?;
    let surfaces: usize = parts.iter().map(|p| p.collision.surfaces.len()).sum();
    let out = convert::collision_parts(&donor, parts, blank_others)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    std::fs::write(&a.out, &out).with_context(|| format!("writing {}", a.out.display()))?;
    println!("{surfaces} surface(s) -> {} ({} bytes, walks exactly)", a.out.display(), out.len());
    Ok(())
}

pub fn run(a: CollisionArgs) -> Result<()> {
    let canvas = CANVASES
        .iter()
        .find(|c| c.scenario.eq_ignore_ascii_case(&a.canvas))
        .with_context(|| {
            let known: Vec<&str> = CANVASES.iter().map(|c| c.scenario).collect();
            format!(
                "no host is known in canvas {:?}; known: {known:?}",
                a.canvas
            )
        })?;

    let mut staged = blam_sbsp::ce::load(&a.collision)
        .map_err(|e| anyhow::anyhow!("{e}"))
        .with_context(|| format!("reading {}", a.collision.display()))?;
    let ce_bounds = staged
        .collision
        .bounds()
        .context("the collision BSP has no vertices")?;
    let h2_panes = prepare_glass(&staged.manifest.source_layout, a.whole_glass, &mut staged.collision);
    let tail = staged.manifest.scenery_surfaces.unwrap_or_default();
    if tail.physics_only != 0 || tail.ray_only != 0 {
        anyhow::ensure!(a.own_bsp && staged.manifest.source_layout == "h2_mcc",
            "separate scenery collision requires a Halo 2 staging and --own-bsp");
    }

    let idx = index::build(&a.src.paks)?;
    let shipped_bsp = |leaf: &str| -> Result<Vec<u8>> {
        let want = format!(
            "/solo/{}/_generated_/{}-scenario_structure_bsp.ubulk",
            canvas.scenario, leaf
        )
        .to_lowercase();
        let entry = idx
            .tags
            .iter()
            .find(|e| {
                e.path.to_lowercase().ends_with(&want)
                    && !crate::extract::is_override(&idx.containers[e.container])
            })
            .with_context(|| format!("no shipped {} {leaf} in the containers", canvas.scenario))?;
        println!("{}", entry.path);
        idx.read(entry, None, &a.src.oodle_roots())
    };
    if a.own_bsp {
        let donor = shipped_bsp(canvas.kd_template)?;
        println!("  donor    {} bytes ({})", donor.len(), canvas.kd_template);
        let delta = match &a.delta {
            Some(d) if d.len() == 3 => [d[0], d[1], d[2]],
            _ => [0.0, 0.0, a.lift],
        };
        println!(
            "  delta    ({:.3}, {:.3}, {:.3})",
            delta[0], delta[1], delta[2]
        );
        // Each surface keeps its CE material, and the BSP gets the game's
        // material for each (write_collision_materials).
        let materials = staged.manifest.materials.clone();
        // Scenery collision goes into the BSP tree, where projectiles meet
        // it (blam_sbsp::scenery; bullets went through the Covenant shields,
        // playtest 2026-10-03). A map whose scenery overflows one
        // definition's 16-bit tables (Timberland's trees) keeps the BSP in
        // definition 0 and puts the scenery behind instances of its own, at
        // most 8,192 surfaces each so every surface keeps a key of its own in
        // the structure body, each piece with a tree of its own.
        let mut collision = staged.collision;
        let mut scenery = Vec::new();
        let source_surfaces = collision.surfaces.len();
        // A map with no scenery can overflow by itself too: an empty tail.
        let (physics, rays) = blam_sbsp::scenery::take_separate(&mut collision, tail, convert::MAX_SURFACE_KEYS)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let source_tail_first = source_surfaces - tail.surfaces;
        let ordinary_end = collision.surfaces.len();
        if ordinary_end > source_tail_first || !blam_sbsp::scenery::fits(&collision) {
            let (c, pieces, placed) =
                blam_sbsp::scenery::place(collision, source_tail_first, convert::MAX_SURFACE_KEYS)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            collision = c;
            scenery = pieces;
            match placed {
                blam_sbsp::scenery::Placed::Tree(r) => println!(
                    "  scenery  {} scenery surface(s) of {} object(s) in the BSP tree: {} leaf split(s), nodes {} -> {}, leaves {} -> {}, 2D references {} -> {}",
                    r.surfaces, tail.objects, r.splits, r.nodes.0, r.nodes.1, r.leaves.0, r.leaves.1, r.references.0, r.references.1
                ),
                blam_sbsp::scenery::Placed::Pieces(why) => println!(
                    "  scenery  {why}: {} scenery surface(s) of {} object(s) go to {} instance(s) of their own",
                    ordinary_end - source_tail_first,
                    tail.objects,
                    scenery.len()
                ),
            }
        }
        let ordinary = scenery.len();
        let ray_only = rays.len();
        if !physics.is_empty() || !rays.is_empty() {
            println!("  scenery  {} physics-only and {} ray-only surface(s) in separate instances",
                tail.physics_only, tail.ray_only);
            scenery.extend(physics);
            scenery.extend(rays);
        }
        let mut receipt = if a.receipt.is_some() {
            let counts: Vec<_> = scenery.iter().map(|p| p.surfaces.len()).collect();
            let mut ranges = if ordinary == 0 { vec![] }
                else { source_tail_ranges(&counts[..ordinary], source_tail_first, ordinary_end)? };
            ranges.extend(source_tail_ranges(&counts[ordinary..], ordinary_end, source_surfaces)?);
            let pieces: Vec<_> = scenery.iter().zip(ranges).enumerate().map(|(index, (p, range))| {
                let bounds = p.bounds().expect("nonempty collision piece");
                let mut piece = serde_json::json!({"piece": index, "surfaces": p.surfaces.len(),
                    "source_surface_range": range,
                    "source_kind": if range.is_some() { "standalone_tail" } else { "shed_noncontiguous" },
                    "bounds_wu": {"min": ([0,1,2].map(|i| bounds.min[i]+delta[i])),
                                   "max": ([0,1,2].map(|i| bounds.max[i]+delta[i]))}});
                if index >= ordinary {
                    let mode = if index < scenery.len() - ray_only { "physics_only" } else { "ray_only" };
                    piece["collision_mode"] = mode.into();
                }
                piece
            }).collect();
            Some(serde_json::json!({"schema": "mjolnir-collision-pieces-v1",
                "coordinate_space": "blam_world_units_z_up", "metres_per_wu": 3.048,
                "source_manifest": a.collision, "source_manifest_sha256": sha256(&std::fs::read(&a.collision)?),
                "source_binary_sha256": sha256(&std::fs::read(a.collision.with_extension("bin"))?),
                "source_surfaces": source_surfaces, "source_tail_range": [source_tail_first,source_surfaces],
                "tail_linked_in_host": scenery.is_empty(), "delta_wu": delta,
                "range_semantics": "half-open source surface indices before packing; no guessed fixed batch size",
                "pieces": pieces}))
        } else { None };
        let scenario_bsp = a.bsp_index.unwrap_or(canvas.bsp_index as u8);
        let breakable = should_enable_breakable(&staged.manifest.source_layout, &collision, &scenery);
        let (mut out, r) = convert::convert_own_filtered(
            &donor,
            collision,
            scenery,
            ray_only,
            delta,
            scenario_bsp,
            !materials.is_empty(),
            breakable,
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        if r.breakable_panes > 0 {
            println!(
                "  breakable {} pane(s) in {} sheet(s), in the key table and its MOPP",
                r.breakable_panes,
                r.breakable_sheets.len()
            );
            // The sheets in staged world units, for tools/level/
            // split_breakable_glass.py and the level loader.
            let sheets = glass_sheets(
                &r.breakable_sheets,
                &staged.manifest.source_layout,
                h2_panes,
                delta,
            );
            let path = a.out.with_extension("sbsp.breakables.json");
            std::fs::write(&path, serde_json::to_string_pretty(&serde_json::json!({"units": "halo_wu", "sheets": sheets}))?)
                .with_context(|| format!("writing {}", path.display()))?;
        }
        if a.bsp_index.is_some() {
            // The donor's own headers and shapes still name its index.
            let (o, n) =
                convert::retarget_bsp(&out, scenario_bsp).map_err(|e| anyhow::anyhow!("{e}"))?;
            out = o;
            println!("  bsp      built for scenario index {scenario_bsp} ({n} kd header(s) and shape(s) set)");
        }
        if !r.scenery.instances.is_empty() {
            println!(
                "  scenery  {} surface(s) behind instance(s) {:?}",
                r.scenery.surfaces, r.scenery.instances
            );
        }
        for (instance, surfaces) in &r.glass {
            println!("  glass    {surfaces} surface(s) behind instance {instance}, out of the shell and definition 0");
        }
        // `level bake` lowers instance 0 a hair below the shell it copies, and
        // only if it still knows it for the copy.
        use blam_sbsp::pathfinding::{shell_collision, shell_copies};
        match shell_collision(&out).and_then(|shell| shell_copies(&out, &shell)) {
            Ok(copies) if copies.first() == Some(&true) => {}
            Ok(_) => println!("  warning  instance 0 is not cut as the shell is: the bake cannot lower it, and AI may stand on no sector"),
            Err(e) => println!("  warning  no copy of the shell looked for ({e})"),
        }
        let names = write_collision_materials(&mut out, &materials, &idx, &a.src.oodle_roots())?;
        let mut tally: std::collections::BTreeMap<&str, usize> = Default::default();
        for n in &names {
            *tally.entry(n.as_str()).or_default() += 1;
        }
        println!(
            "  material {} collision material(s): {}",
            names.len(),
            tally
                .iter()
                .map(|(n, c)| format!("{n} x{c}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let b = r.bounds;
        println!(
            "  terrain  x[{:.2}, {:.2}] y[{:.2}, {:.2}] z[{:.2}, {:.2}], {} surface(s) in the shell and definition 0",
            b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2], r.surfaces
        );
        println!(
            "  havok    structure_physics: {} shell + {} kept + {} new key(s), {} B; kd roots {:?}",
            r.structure.shell, r.structure.kept, r.structure.added, r.structure.code, r.kd_roots
        );
        std::fs::write(&a.out, &out).with_context(|| format!("writing {}", a.out.display()))?;
        if let (Some(path), Some(ref mut receipt)) = (&a.receipt, &mut receipt) {
            let pieces = receipt["pieces"].as_array_mut().expect("receipt pieces");
            anyhow::ensure!(pieces.len() == r.scenery.instances.len(), "converted instance count changed");
            let surfaces: u64 = pieces.iter().map(|p| p["surfaces"].as_u64().unwrap()).sum();
            anyhow::ensure!(surfaces == r.scenery.surfaces as u64,
                "packing changed surface counts; no exact-range receipt can be emitted");
            for (piece, instance) in pieces.iter_mut().zip(&r.scenery.instances) {
                piece["instance"] = serde_json::json!(instance);
            }
            if !r.glass.is_empty() {
                receipt["glass"] = r.glass.iter().map(|(i, n)| serde_json::json!({"instance": i, "surfaces": n})).collect();
            }
            receipt["output"] = serde_json::json!(a.out);
            receipt["output_sha256"] = serde_json::json!(sha256(&out));
            std::fs::write(path, serde_json::to_vec_pretty(receipt)?)
                .with_context(|| format!("writing {}", path.display()))?;
            println!("  receipt  {} (actual instance/source ranges)", path.display());
        }
        println!(
            "wrote {} ({} bytes, walks exactly)",
            a.out.display(),
            out.len()
        );
        let transform = Transform {
            delta,
            canvas: canvas.scenario.to_string(),
            bsp_tag: canvas.bsp_tag.to_string(),
            bsp_index: canvas.bsp_index,
            scenario_bsp_index: scenario_bsp as usize,
            world_bounds: Bounds {
                min: b.min,
                max: b.max,
            },
            host: HostOut {
                definition: 0,
                instance: 0,
                group: 0,
            },
            parked: r.parked,
            own_bsp: true,
        };
        let tpath = a.transform.clone().unwrap_or_else(|| {
            let mut p = a.out.clone().into_os_string();
            p.push(".transform.json");
            PathBuf::from(p)
        });
        std::fs::write(
            &tpath,
            serde_json::to_string_pretty(&transform)?
                + "
",
        )
        .with_context(|| format!("writing {}", tpath.display()))?;
        println!("wrote {}", tpath.display());
        return Ok(());
    }
    let donor = shipped_bsp(canvas.bsp_tag)?;
    println!("  canvas   {} bytes", donor.len());
    let shell = if a.keep_canvas_shell {
        None
    } else {
        Some(ShellOptions {
            kd_template: shipped_bsp(canvas.kd_template)?,
        })
    };

    let mut opts = Options {
        host: canvas.host,
        delta: convert::delta_to_anchor(ce_bounds, canvas.anchor),
        park: Park::Footprint {
            margin: a.park_margin,
        },
        park_z: a.park_z,
        shell,
        bsp_index: canvas.bsp_index as u8,
        keep_materials: false,
        breakable: should_enable_breakable(&staged.manifest.source_layout, &staged.collision, &[]),
    };
    if let Some(p) = &a.anchor {
        if p.len() != 3 {
            bail!("--anchor takes three numbers");
        }
        opts.delta = convert::delta_to_anchor(ce_bounds, [p[0], p[1], p[2]]);
    }
    if let Some(d) = &a.delta {
        if d.len() != 3 {
            bail!("--delta takes three numbers");
        }
        opts.delta = [d[0], d[1], d[2]];
    }
    if a.no_park {
        opts.park = Park::None;
    } else if let Some(ids) = &a.park {
        opts.park = Park::Listed(ids.clone());
    }
    println!(
        "  CE       x[{:.2}, {:.2}] y[{:.2}, {:.2}] z[{:.2}, {:.2}], {} surface(s)",
        ce_bounds.min[0],
        ce_bounds.max[0],
        ce_bounds.min[1],
        ce_bounds.max[1],
        ce_bounds.min[2],
        ce_bounds.max[2],
        staged.collision.surfaces.len()
    );
    println!(
        "  delta    ({:.3}, {:.3}, {:.3})",
        opts.delta[0], opts.delta[1], opts.delta[2]
    );

    let (out, r) =
        convert::convert(&donor, staged.collision, &opts).map_err(|e| anyhow::anyhow!("{e}"))?;
    let b = r.bounds;
    println!(
        "  terrain  x[{:.2}, {:.2}] y[{:.2}, {:.2}] z[{:.2}, {:.2}]",
        b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2]
    );
    println!(
        "  host     definition {} ({} surface(s), {} fan-split), instance {}, group {} (sphere r {:.2})",
        opts.host.definition, r.surfaces, r.split, opts.host.instance, opts.host.group, r.sphere_radius
    );
    println!(
        "  mopp     definition {} B, group {} B, cluster {} B",
        r.definition_code, r.group_code, r.cluster_code
    );
    println!(
        "  parked   {} canvas instance(s) at z {}",
        r.parked.len(),
        a.park_z
    );
    // Every instance of the host definition carries the terrain, each at its
    // own frame; any but the host that is not parked is a second copy.
    let sharing: Vec<usize> = convert::instances_of(&out, opts.host.definition)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .into_iter()
        .filter(|i| *i != opts.host.instance && !r.parked.contains(i))
        .collect();
    if !sharing.is_empty() {
        println!("  WARNING  instance(s) {sharing:?} also name definition {} and now carry the terrain too", opts.host.definition);
    }
    println!(
        "  havok    structure_physics rebuilt: {} shell + {} kept + {} new key(s), {} dropped, {} B",
        r.structure.shell, r.structure.kept, r.structure.added, r.structure.dropped, r.structure.code
    );
    if !r.kd_roots.is_empty() {
        println!(
            "  kd       host added to collision kd root node(s) {:?}",
            r.kd_roots
        );
    }
    println!(
        "  shell    {}",
        if a.keep_canvas_shell {
            "the canvas's own (inside test unchanged)"
        } else {
            "the terrain, pass-through supernode (inside test follows the CE map)"
        }
    );

    std::fs::write(&a.out, &out).with_context(|| format!("writing {}", a.out.display()))?;
    println!(
        "wrote {} ({} bytes, walks exactly)",
        a.out.display(),
        out.len()
    );

    let transform = Transform {
        delta: opts.delta,
        canvas: canvas.scenario.to_string(),
        bsp_tag: canvas.bsp_tag.to_string(),
        bsp_index: canvas.bsp_index,
        scenario_bsp_index: canvas.bsp_index,
        world_bounds: Bounds {
            min: b.min,
            max: b.max,
        },
        host: HostOut {
            definition: opts.host.definition,
            instance: opts.host.instance,
            group: opts.host.group,
        },
        parked: r.parked,
        own_bsp: false,
    };
    let tpath = a.transform.clone().unwrap_or_else(|| {
        let mut p = a.out.clone().into_os_string();
        p.push(".transform.json");
        PathBuf::from(p)
    });
    std::fs::write(&tpath, serde_json::to_string_pretty(&transform)? + "\n")
        .with_context(|| format!("writing {}", tpath.display()))?;
    println!("wrote {}", tpath.display());
    println!("  This is game content. Keep it local; the repository does not take tag data.");
    Ok(())
}

/// The 29 collision materials shipped as `shaders\<name>` tags in CU4.
const GAME_MATERIALS: &[&str] = &[
    "brittle",
    "brittle_glass",
    "brittle_glass_for",
    "brittle_glass_reinforced",
    "default_material",
    "energy_hologram",
    "energy_shield_thick_cov_jackal",
    "energy_shield_thin_cov_elite",
    "hard_metal_solid",
    "hard_metal_thick",
    "hard_metal_thick_for",
    "hard_metal_thick_hum",
    "hard_metal_thin",
    "hard_terrain_ice",
    "hard_terrain_stone",
    "invalid",
    "liquid_thin_water",
    "soft_floodflesh",
    "soft_organic_cloth",
    "soft_organic_plant",
    "soft_terrain_snow",
    "tough_inorganic_rubber",
    "tough_organic_wood",
    "tough_terrain_dirt",
    "tough_terrain_grass",
    "tough_terrain_gravel",
    "tough_terrain_mud",
    "tough_terrain_sand",
    "tough_terrain_woodfloor",
];

const MATERIAL_ALIASES: &[(&str, &str)] = &[
    ("hard_terrain_glass_unbreakable", "brittle_glass_reinforced"),
    ("hard_terrain_glass", "brittle_glass"),
    ("brittle_glass_unbreakable", "brittle_glass_reinforced"),
    ("brittle_glass_for_unbreakable", "brittle_glass_reinforced"),
    ("glass_unbreakable", "brittle_glass_reinforced"),
    ("glass_reinforced", "brittle_glass_reinforced"),
    ("glass_breakable", "brittle_glass"),
    ("glass", "brittle_glass"),
    ("tough_inorganic_plastic", "tough_inorganic_rubber"),
    ("tough_inorganic_polymer", "tough_inorganic_rubber"),
    ("plastic", "tough_inorganic_rubber"),
    ("polymer", "tough_inorganic_rubber"),
    ("rubber", "tough_inorganic_rubber"),
    ("tough_terrain_carpet", "soft_organic_cloth"),
    ("carpet", "soft_organic_cloth"),
    ("cloth", "soft_organic_cloth"),
    ("fabric", "soft_organic_cloth"),
    ("hard_terrain_concrete", "hard_terrain_stone"),
    ("hard_terrain_rock", "hard_terrain_stone"),
    ("hard_terrain_asphalt", "hard_terrain_stone"),
    ("concrete", "hard_terrain_stone"),
    ("rock", "hard_terrain_stone"),
    ("stone", "hard_terrain_stone"),
    ("asphalt", "hard_terrain_stone"),
    ("brick", "hard_terrain_stone"),
    ("slate", "hard_terrain_stone"),
    ("hard_terrain_metal", "hard_metal_thick"),
    ("hard_metal", "hard_metal_thick"),
    ("hard_metal_for", "hard_metal_thick_for"),
    ("hard_metal_hum", "hard_metal_thick_hum"),
    ("metal_thick", "hard_metal_thick"),
    ("metal_solid", "hard_metal_solid"),
    ("metal_thin", "hard_metal_thin"),
    ("metal_grating", "hard_metal_thin"),
    ("metal_hollow", "hard_metal_thin"),
    ("grating", "hard_metal_thin"),
    ("ladder", "hard_metal_thin"),
    ("metal_ladder", "hard_metal_thin"),
    ("metal", "hard_metal_thick"),
    ("forerunner_metal", "hard_metal_thick_for"),
    ("forerunner", "hard_metal_thick_for"),
    ("energy", "energy_hologram"),
    ("hologram", "energy_hologram"),
    ("force_field", "energy_hologram"),
    ("hard_light", "energy_hologram"),
    ("energy_shield", "energy_shield_thin_cov_elite"),
    ("energy_shield_thin", "energy_shield_thin_cov_elite"),
    ("energy_shield_elite", "energy_shield_thin_cov_elite"),
    ("energy_shield_thick", "energy_shield_thick_cov_jackal"),
    ("energy_shield_jackal", "energy_shield_thick_cov_jackal"),
    ("liquid_thin", "liquid_thin_water"),
    ("liquid", "liquid_thin_water"),
    ("water", "liquid_thin_water"),
    ("liquid_water", "liquid_thin_water"),
    ("liquid_thick_water", "liquid_thin_water"),
    ("soft_terrain", "soft_terrain_snow"),
    ("snow", "soft_terrain_snow"),
    ("ice", "hard_terrain_ice"),
    ("tough_terrain", "tough_terrain_dirt"),
    ("dirt", "tough_terrain_dirt"),
    ("soil", "tough_terrain_dirt"),
    ("grass", "tough_terrain_grass"),
    ("turf", "tough_terrain_grass"),
    ("gravel", "tough_terrain_gravel"),
    ("mud", "tough_terrain_mud"),
    ("sand", "tough_terrain_sand"),
    ("wood", "tough_organic_wood"),
    ("bark", "tough_organic_wood"),
    ("timber", "tough_organic_wood"),
    ("woodfloor", "tough_terrain_woodfloor"),
    ("wood_floor", "tough_terrain_woodfloor"),
    ("plant", "soft_organic_plant"),
    ("foliage", "soft_organic_plant"),
    ("leaves", "soft_organic_plant"),
    ("flesh", "soft_floodflesh"),
    ("flood", "soft_floodflesh"),
];

fn exact_game_material(name: &str) -> Option<&'static str> {
    GAME_MATERIALS.iter().copied().find(|&g| g == name)
}

fn infer_from_tokens(text: &str) -> Option<&'static str> {
    let tokens: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_ascii_lowercase())
        .collect();
    let has = |w: &str| tokens.iter().any(|t| t == w);
    let has_any = |ws: &[&str]| ws.iter().any(|&w| has(w));

    if has("shield") {
        return Some(if has("jackal") || has("thick") {
            "energy_shield_thick_cov_jackal"
        } else {
            "energy_shield_thin_cov_elite"
        });
    }
    if has_any(&["hologram", "holo"]) {
        return Some("energy_hologram");
    }
    if has("glass") {
        return Some(if has_any(&["reinforced", "unbreakable"]) {
            "brittle_glass_reinforced"
        } else if has("forerunner") {
            "brittle_glass_for"
        } else {
            "brittle_glass"
        });
    }
    if has("water") || has("liquid") {
        return Some("liquid_thin_water");
    }
    if has("snow") {
        return Some("soft_terrain_snow");
    }
    if has("ice") {
        return Some("hard_terrain_ice");
    }
    if has_any(&["ladder", "grating"]) {
        return Some("hard_metal_thin");
    }
    if has("forerunner") {
        return Some("hard_metal_thick_for");
    }
    if has("metal") {
        return Some(if has("thin") {
            "hard_metal_thin"
        } else if has("solid") {
            "hard_metal_solid"
        } else {
            "hard_metal_thick"
        });
    }
    if has_any(&["carpet", "cloth", "fabric"]) {
        return Some("soft_organic_cloth");
    }
    if has_any(&["plastic", "polymer", "rubber"]) {
        return Some("tough_inorganic_rubber");
    }
    if has("woodfloor") {
        return Some("tough_terrain_woodfloor");
    }
    if has_any(&["wood", "bark", "timber"]) {
        return Some("tough_organic_wood");
    }
    if has_any(&["plant", "foliage", "leaves", "leaf", "fern"]) {
        return Some("soft_organic_plant");
    }
    if has_any(&["grass", "turf"]) {
        return Some("tough_terrain_grass");
    }
    if has("gravel") {
        return Some("tough_terrain_gravel");
    }
    if has("mud") {
        return Some("tough_terrain_mud");
    }
    if has("sand") {
        return Some("tough_terrain_sand");
    }
    if has_any(&["dirt", "soil"]) {
        return Some("tough_terrain_dirt");
    }
    if has_any(&["stone", "rock", "concrete", "cliff", "boulder", "brick"]) {
        return Some("hard_terrain_stone");
    }
    None
}

/// Normalize a raw material name (and optional `shader_path`) onto one of the
/// 29 shipped CU4 `GAME_MATERIALS`, preserving exact matches unchanged.
fn normalize_game_material(raw: &str, shader_path: &str) -> &'static str {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(exact) = exact_game_material(&lower) {
        if exact != "default_material" {
            return exact;
        }
    }
    if !lower.is_empty() && lower != "default_material" {
        let mut stem = lower.as_str();
        loop {
            if let Some(exact) = exact_game_material(stem) {
                return exact;
            }
            if let Some(&(_, target)) = MATERIAL_ALIASES.iter().find(|&&(from, _)| from == stem) {
                return target;
            }
            match stem.rfind('_') {
                Some(i) => stem = &stem[..i],
                None => break,
            }
        }
        if let Some(inferred) = infer_from_tokens(&lower) {
            return inferred;
        }
    }
    if !shader_path.is_empty() {
        if let Some(inferred) = infer_from_tokens(shader_path) {
            return inferred;
        }
    }
    "default_material"
}

fn resolve_material(m: &blam_sbsp::ce::Material) -> &'static str {
    if let Some(h2) = m.h2_material.as_deref() {
        let resolved = normalize_game_material(h2, "");
        if resolved != "default_material" {
            return resolved;
        }
    }
    if let Some(gm) = m.game_material.as_deref() {
        let resolved = normalize_game_material(gm, &m.shader_path);
        if resolved != "default_material" {
            return resolved;
        }
    }
    if m.material_type.is_some() {
        let ce = game_material_for(m.material_type);
        if ce != "default_material" {
            return ce;
        }
    }
    normalize_game_material("", &m.shader_path)
}

/// Compare the interiors, including boxes flat on a common plane. Two
/// adjacent sheets can share an edge without either covering the other.
fn glass_boxes_overlap(a: &convert::BreakableSheet, b: &convert::BreakableSheet) -> bool {
    (0..3).all(|i| {
        let lo = a.min[i].max(b.min[i]);
        let hi = a.max[i].min(b.max[i]);
        lo < hi || (lo == hi && a.min[i] == a.max[i] && b.min[i] == b.max[i])
    })
}

/// A sloping CE window can have two sheets with overlapping bounds, as
/// on Prisoner. Send the collision polygons for both so the splitter and
/// loader can distinguish them. Isolated CE sheets keep the box test, which
/// also catches trim and glow drawn slightly off the glass on Coldsnap.
fn glass_sheets(
    sheets: &[convert::BreakableSheet],
    layout: &str,
    h2_panes: bool,
    delta: [f32; 3],
) -> Vec<serde_json::Value> {
    let back = |v: [f32; 3]| [v[0] - delta[0], v[1] - delta[1], v[2] - delta[2]];
    sheets
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut sheet = serde_json::json!({
                "instance": s.instance, "set": s.set, "min": back(s.min), "max": back(s.max)
            });
            let overlapping_ce = matches!(layout, "h1_classic" | "h1_mcc")
                && sheets
                    .iter()
                    .enumerate()
                    .any(|(j, other)| i != j && glass_boxes_overlap(s, other));
            if h2_panes || overlapping_ce {
                sheet["panes"] = s
                    .panes
                    .iter()
                    .map(|p| p.iter().map(|&v| back(v)).collect::<Vec<_>>())
                    .collect();
            }
            sheet
        })
        .collect()
}

fn should_enable_breakable(
    source_layout: &str,
    base: &blam_sbsp::ce::Collision,
    pieces: &[blam_sbsp::ce::Collision],
) -> bool {
    source_layout == "h2_mcc"
        || base.surfaces.iter().any(|s| s.flags & 0x08 != 0)
        || pieces
            .iter()
            .any(|p| p.surfaces.iter().any(|s| s.flags & 0x08 != 0))
}

/// Keep Halo 2's shard numbers for `pack16::breakable_panes` and send the
/// collision polygons to the mesh splitter. Instanced glass has no numbers
/// but needs the same precise outlines to keep nearby metal frames intact.
/// Other sources and legacy meshes (`--whole-glass`) break by whole sheets.
fn prepare_glass(source_layout: &str, whole: bool, collision: &mut blam_sbsp::ce::Collision) -> bool {
    if source_layout == "h2_mcc" && !whole {
        return true;
    }
    collision.surfaces.iter_mut().for_each(|s| s.breakable = -1);
    false
}

/// The game material a CE shader `material type` becomes: the name of a
/// globals `materials` entry that ships a `shaders\<name>` render method
/// (the shipped BSPs' collision materials point at those).
fn game_material_for(ce_type: Option<u16>) -> &'static str {
    match ce_type {
        Some(0) => "tough_terrain_dirt",
        Some(1) => "tough_terrain_sand",
        Some(2) => "hard_terrain_stone",
        Some(3) => "soft_terrain_snow",
        Some(4) => "tough_organic_wood",
        Some(5) | Some(6) => "hard_metal_thin",
        Some(7) => "hard_metal_thick",
        Some(8) => "tough_inorganic_rubber",
        Some(9) => "brittle_glass",
        Some(10) => "energy_hologram",
        Some(28) => "liquid_thin_water",
        Some(29) => "soft_organic_plant",
        Some(31) => "hard_terrain_ice",
        _ => "default_material",
    }
}

fn text_of(v: &blam_tag::Scalar) -> String {
    match v {
        blam_tag::Scalar::Text(t) => t.clone(),
        other => other.display().trim_matches('"').to_string(),
    }
}

/// Give the converted BSP one `collision materials` entry per CE collision
/// material, in CE order, so a surface's kept material index finds its own:
/// the render method is the game's `shaders\<material>` and the runtime
/// global material index is that material's place in `globals`. Footsteps,
/// tire dust and bullet impacts are picked from these.
fn write_collision_materials(
    file: &mut Vec<u8>,
    materials: &[blam_sbsp::ce::Material],
    idx: &index::Index,
    oodle: &[PathBuf],
) -> Result<Vec<String>> {
    use blam_tag::patch::{self, ElementOp};

    let read_tag = |suffix: &str| -> Result<Vec<u8>> {
        let want = suffix.to_lowercase();
        let entry = idx
            .tags
            .iter()
            .find(|e| e.path.to_lowercase().ends_with(&want))
            .with_context(|| format!("no {suffix} in the containers"))?;
        idx.read(entry, None, oodle)
    };
    let resolve = |bytes: &[u8], path: &str| -> Result<blam_tag::Scalar> {
        let tag = TagFile::parse(bytes, Some(bytes.len()))?;
        let l = tag.layout()?;
        let block = tag.read_data(&l)?;
        Ok(patch::resolve(&l, bytes, &block, path)?.current)
    };

    // globals: material name -> index.
    let globals = read_tag("/tags/globals/globals-globals.ubulk")?;
    let mut global_index = std::collections::HashMap::new();
    {
        let tag = TagFile::parse(&globals, Some(globals.len()))?;
        let l = tag.layout()?;
        let block = tag.read_data(&l)?;
        for i in 0.. {
            match patch::resolve(&l, &globals, &block, &format!("materials[{i}].name")) {
                Ok(t) => {
                    global_index.insert(text_of(&t.current), i as i64);
                }
                Err(_) => break,
            }
        }
    }

    // One entry per CE material; the shader's own `material name` decides the
    // global index (shaders\invalid is hard_metal_solid, not "invalid").
    let mut wanted = Vec::new();
    let mut names = Vec::new();
    for m in materials {
        let name = resolve_material(m).to_string();
        let shader = read_tag(&format!("/tags/shaders/{name}-shader.ubulk"))
            .with_context(|| format!("no shipped shaders\\{name} for {}", m.shader_path))?;
        let material_name = text_of(&resolve(&shader, "material name")?);
        let global = *global_index.get(&material_name).with_context(|| {
            format!("shaders\\{name} names material {material_name:?}, not in globals")
        })?;
        wanted.push((format!("rmsh:shaders\\{name}"), global));
        names.push(name);
    }
    if wanted.is_empty() {
        return Ok(names);
    }

    // Size the block by duplicating or removing elements of the donor's own.
    let edit = |file: &mut Vec<u8>, op: ElementOp| -> Result<()> {
        let tag = TagFile::parse(file, Some(file.len()))?;
        let l = tag.layout()?;
        let block = tag.read_data(&l)?;
        let (out, _) = patch::edit_elements(&l, file, &block, "collision materials", op)?;
        *file = out;
        Ok(())
    };
    let count = || -> Result<usize> {
        let mut n = 0;
        while resolve(file, &format!("collision materials[{n}].render method")).is_ok() {
            n += 1;
        }
        Ok(n)
    };
    let mut have = count()?;
    if have == 0 {
        bail!("the donor BSP has no collision materials to clone");
    }
    while have < wanted.len() {
        edit(file, ElementOp::Duplicate(0))?;
        have += 1;
    }
    while have > wanted.len() {
        edit(file, ElementOp::Remove(have - 1))?;
        have -= 1;
    }
    for (i, (reference, global)) in wanted.iter().enumerate() {
        set_field(
            file,
            &format!("collision materials[{i}].render method"),
            &crate::parse_reference(reference)?,
        )?;
        set_field(
            file,
            &format!("collision materials[{i}].runtime global material index"),
            &blam_tag::Scalar::Int(*global),
        )?;
    }
    Ok(names)
}

fn set_field(file: &mut Vec<u8>, path: &str, value: &blam_tag::Scalar) -> Result<()> {
    let tag = TagFile::parse(file, Some(file.len()))?;
    let l = tag.layout()?;
    let block = tag.read_data(&l)?;
    let target = blam_tag::patch::resolve(&l, file, &block, path)?;
    // References (and string ids) live in the text section.
    let (out, _) = if target.section.is_some() {
        blam_tag::patch::set_text(&l, file, &block, path, value)?
    } else {
        blam_tag::patch::set(&l, file, &block, path, value)?
    };
    *file = out;
    Ok(())
}

#[cfg(test)]
mod plan_tests {
    use super::*;

    #[test]
    fn overlapping_ce_glass_emits_separate_polygons_in_staged_coordinates() {
        let pane = |set, min, max, polygon| convert::BreakableSheet {
            instance: 7,
            set,
            min,
            max,
            panes: vec![polygon],
        };
        let a = pane(
            0,
            [1., 2., 3.],
            [5., 2.1, 4.],
            vec![[1., 2., 4.], [5., 2., 4.], [4., 2.1, 3.]],
        );
        let b = pane(
            1,
            [1., 2., 3.],
            [4., 2.1, 4.],
            vec![[1., 2., 4.], [4., 2.1, 3.], [2., 2.1, 3.]],
        );
        let c = pane(
            2,
            [1., 2., 4.],
            [5., 2., 5.],
            vec![[1., 2., 4.], [5., 2., 4.], [5., 2., 5.]],
        );
        let sheets = [a, b, c];
        for layout in ["h1_classic", "h1_mcc"] {
            let result = glass_sheets(&sheets, layout, false, [1., 2., 3.]);
            assert_eq!(result[0]["panes"][0][1], serde_json::json!([4., 0., 1.]));
            assert_eq!(result[1]["panes"][0][2][0], 1.);
            assert_eq!(result[1]["panes"][0][2][2], 0.);
            assert_eq!(result[1]["set"], 1);
            assert_eq!(result[1]["instance"], 7);
            assert_eq!(
                result[2],
                serde_json::json!({"instance": 7, "set": 2, "min": [0., 0., 1.], "max": [4., 0., 2.]})
            );
        }
        for layout in ["h2_mcc", "h3_mcc", "haloreach_mcc", "halo4_mcc", ""] {
            let result = glass_sheets(&sheets, layout, false, [0.; 3]);
            assert!(result.iter().all(|s| s.get("panes").is_none()));
        }
        let precise = glass_sheets(&sheets, "h2_mcc", true, [0.; 3]);
        assert!(precise
            .iter()
            .all(|s| s["panes"].as_array().unwrap().len() == 1));
    }

    #[test]
    fn flat_ce_glass_needs_area_overlap_not_edge_contact() {
        let pane = |set, x| convert::BreakableSheet {
            instance: 1,
            set,
            min: [x, 0., 0.],
            max: [x + 2., 1., 0.],
            panes: vec![vec![[x, 0., 0.], [x, 1., 0.], [x + 2., 1., 0.]]],
        };
        let flags = |x| {
            glass_sheets(&[pane(0, 0.), pane(1, x)], "h1_classic", false, [0.; 3])
                .iter()
                .map(|s| s.get("panes").is_some())
                .collect::<Vec<_>>()
        };
        assert_eq!(flags(1.), [true, true]);
        assert_eq!(flags(2.), [false, false]);
        assert_eq!(flags(3.), [false, false]);
    }

    #[test]
    fn shortened_pieces_keep_exact_tail_ranges_without_claiming_shed_order() {
        assert_eq!(source_tail_ranges(&[3, 2, 4, 7], 11, 20).unwrap(),
            vec![Some([11, 14]), Some([14, 16]), Some([16, 20]), None]);
        assert!(source_tail_ranges(&[3, 3], 11, 16).is_err());
        assert!(source_tail_ranges(&[3], 11, 16).is_err());
        assert!(source_tail_ranges(&[0, 5], 11, 16).is_err());
        assert_eq!(source_tail_ranges(&[7], 11, 11).unwrap(), vec![None]);
    }

    #[test]
    fn a_plan_reads_with_its_defaults() {
        let plan: CollisionPlan = serde_json::from_str(
            r#"{"parts": [{"region": 15, "bsp": "hull.bsp.json", "offset": [0.5, 0, -0.1],
                           "node": 2, "material": 15},
                          {"region": 0, "bsp": "a.bsp.json"}],
                "blank_others": true}"#,
        )
        .unwrap();
        assert!(plan.blank_others);
        assert_eq!(plan.parts[0].node, Some(2));
        assert_eq!(plan.parts[0].offset, [0.5, 0.0, -0.1]);
        assert_eq!(plan.parts[1].offset, [0.0; 3]);
        assert_eq!(plan.parts[1].material, None);
    }

    #[test]
    fn a_plan_with_a_misspelt_field_is_refused() {
        let plan = serde_json::from_str::<CollisionPlan>(r#"{"parts": [], "blank_other": true}"#);
        assert!(plan.is_err());
    }

    #[test]
    fn material_aliases_normalize_across_all_mcc_engines() {
        for &gm in GAME_MATERIALS {
            assert_eq!(normalize_game_material(gm, ""), gm);
        }
        assert_eq!(
            normalize_game_material("hard_terrain_glass_unbreakable", ""),
            "brittle_glass_reinforced"
        );
        assert_eq!(
            normalize_game_material("tough_inorganic_plastic", ""),
            "tough_inorganic_rubber"
        );
        assert_eq!(
            normalize_game_material("tough_terrain_carpet", ""),
            "soft_organic_cloth"
        );
        assert_eq!(
            normalize_game_material("hard_terrain_concrete", ""),
            "hard_terrain_stone"
        );
        assert_eq!(
            normalize_game_material("hard_metal_thin_hum_grating", ""),
            "hard_metal_thin"
        );
        assert_eq!(
            normalize_game_material("brittle_glass_for_unbreakable", ""),
            "brittle_glass_reinforced"
        );
        assert_eq!(
            normalize_game_material("energy_shield", ""),
            "energy_shield_thin_cov_elite"
        );
        assert_eq!(
            normalize_game_material("ladder", ""),
            "hard_metal_thin"
        );
        assert_eq!(
            normalize_game_material("snow", ""),
            "soft_terrain_snow"
        );
        assert_eq!(
            normalize_game_material("ice", ""),
            "hard_terrain_ice"
        );
        assert_eq!(
            normalize_game_material("water", ""),
            "liquid_thin_water"
        );
        assert_eq!(
            normalize_game_material("forerunner", ""),
            "hard_metal_thick_for"
        );
        assert_eq!(
            normalize_game_material(
                "default_material",
                "levels\\multi\\classic\\ascension\\shaders\\forerunner_panel_skybox"
            ),
            "hard_metal_thick_for"
        );

        let mat = blam_sbsp::ce::Material {
            index: 0,
            shader_class: "rmsh".into(),
            shader_path: "levels\\dlc\\cex_beaver_creek\\shaders\\ca_bcreek_glass_bridge".into(),
            material_type: None,
            game_material: Some("default_material".into()),
            h2_material: Some("hard_terrain_glass_unbreakable".into()),
        };
        assert_eq!(resolve_material(&mat), "brittle_glass_reinforced");
    }

    #[test]
    fn breakable_detection_triggers_on_any_surface_flag_across_games() {
        let plain = blam_sbsp::ce::Collision::default();
        let mut brk = blam_sbsp::ce::Collision::default();
        brk.surfaces.push(blam_sbsp::ce::Surface {
            plane: 0,
            first_edge: 0,
            flags: 0x08,
            breakable: -1,
            material: 0,
        });
        assert!(!should_enable_breakable("haloreach_mcc", &plain, &[]));
        assert!(should_enable_breakable("h2_mcc", &plain, &[]));
        assert!(should_enable_breakable("haloreach_mcc", &brk, &[]));
        assert!(should_enable_breakable("haloreach_mcc", &plain, &[brk.clone()]));
        assert!(should_enable_breakable("halo4_mcc", &plain, &[brk]));
    }

    #[test]
    fn only_halo_2_numbers_its_glass() {
        // Ivory Tower's surface flags (two sided, breakable) and its last shard.
        let glass = |breakable| {
            let mut c = blam_sbsp::ce::Collision::default();
            c.surfaces.push(blam_sbsp::ce::Surface { plane: 0, first_edge: 0, flags: 0x09, breakable, material: 0 });
            c
        };
        let mut h2 = glass(18);
        assert!(prepare_glass("h2_mcc", false, &mut h2));
        assert_eq!(h2.surfaces[0].breakable, 18);
        assert!(!prepare_glass("h2_mcc", true, &mut h2));
        assert_eq!(h2.surfaces[0].breakable, -1);
        // Instanced glass still breaks by the sheet. Its outline is precise
        // even when there isn't a single numbered shard on the map.
        let mut instanced = glass(-1);
        let precise = prepare_glass("h2_mcc", false, &mut instanced);
        assert_eq!(instanced.surfaces[0].breakable, -1);
        let sheet = convert::BreakableSheet {
            instance: 1,
            set: 0,
            min: [0.; 3],
            max: [1., 1., 0.],
            panes: vec![vec![[0.; 3], [1., 0., 0.], [1., 1., 0.]]],
        };
        let listed = glass_sheets(&[sheet], "h2_mcc", precise, [0.; 3]);
        assert_eq!(listed[0]["panes"][0][1], serde_json::json!([1., 0., 0.]));
        for other in ["ce_pc_v7", "h1_mcc", "h1_classic", "h3_mcc", "haloreach_mcc", "halo4_mcc", "halo2a_mcc"] {
            let mut c = glass(18);
            assert!(!prepare_glass(other, false, &mut c));
            assert_eq!(c.surfaces[0].breakable, -1, "{other}");
        }
    }

    #[test]
    #[ignore = "requires local Halo: Reach MCC install with cex_beaver_creek.map"]
    fn reach_cex_beaver_creek_splits_and_packs_cleanly() {
        let map_path = Path::new(
            r"C:\Program Files (x86)\Steam\steamapps\common\Halo The Master Chief Collection\haloreach\maps\cex_beaver_creek.map",
        );
        if !map_path.is_file() {
            return;
        }
        let mut cache = blam_cache::reach::Cache::open(map_path, None).unwrap();
        let sbsp_datum = cache
            .map
            .tags
            .iter()
            .find(|t| t.group == blam_cache::reach::Group::new(b"sbsp") && t.offset.is_some())
            .map(|t| t.datum)
            .unwrap();
        let col = blam_cache::reach::collision::read(&mut cache, sbsp_datum).unwrap();
        let ce = blam_sbsp::ce::parse_bin(&col.collision.to_bin()).unwrap();
        assert!(ce.bsp3d_nodes.len() > 65_535);
        let first = ce.surfaces.len() - col.instance_surfaces;
        let orig_surfaces = ce.surfaces.len();
        let (mut base, pieces, _) = blam_sbsp::scenery::place(
            ce,
            first,
            blam_sbsp::convert::MAX_SURFACE_KEYS,
        )
        .unwrap();
        let breakable = should_enable_breakable("haloreach_mcc", &base, &pieces);
        assert!(breakable);

        blam_sbsp::split::fan_split_fit(&mut base, 4);
        assert!(base.fits_16bit().is_ok());
        assert!(blam_sbsp::pack16::pack_breakable(&base, &|m| m).is_ok());
        assert!(!pieces.is_empty());
        let mut packed_surfaces = base.surfaces.len();
        for mut p in pieces {
            blam_sbsp::split::fan_split_fit(&mut p, 4);
            assert!(p.fits_16bit().is_ok());
            assert!(blam_sbsp::pack16::pack_breakable(&p, &|m| m).is_ok());
            packed_surfaces += p.surfaces.len();
        }
        assert!(packed_surfaces >= orig_surfaces);
    }
}
