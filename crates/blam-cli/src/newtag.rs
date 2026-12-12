//! `mjolnir new-tag`: put a brand-new tag package in front of the game.
//!
//! The package itself is `blam_pack::newtag` — the wrapper built from scratch
//! for the group, the preload list from the body's own references, the Unreal
//! binding and model variants from the donor unless overridden. This command
//! finds the donor, applies `--set` edits to its body, resolves the body's
//! references against the installation, and writes the container triplet.
//!
//! Measured 2026-09-05: a package built this way is registered by the mod
//! container's own `ContainerHeader`, resolved by name the moment a tag
//! references it, and loaded — with `cooked_header_size` left wrong on purpose
//! it still loaded, so that field is not consulted for tag packages.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use blam_tag::TagFile;
use clap::Args;
use ue_asset::package::ZenPackage;

use crate::index;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct NewTagSpec {
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub sets: Vec<String>,
    #[serde(default)]
    pub grafts: Vec<String>,
    #[serde(default)]
    pub keeps: Vec<String>,
    #[serde(default)]
    pub resizes: Vec<String>,
    #[serde(default)]
    pub asset_reference: Option<String>,
    #[serde(default)]
    pub payload: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNewTag {
    pub group: String,
    pub from: String,
    pub to: String,
    pub sets: Vec<String>,
    pub grafts: Vec<String>,
    pub keeps: Vec<String>,
    pub resizes: Vec<String>,
    pub asset_reference: Option<String>,
    pub payload: Option<PathBuf>,
    pub name: Option<String>,
}

#[derive(Args)]
pub struct NewTagArgs {
    #[command(flatten)]
    src: crate::Source,
    /// Optional JSON spec providing `group`, `from`, `to`, `sets`, `grafts`,
    /// `keeps`, `resizes`, `asset_reference`, `payload`, `name`. CLI flags
    /// override fields from the spec.
    #[arg(long)]
    spec_json: Option<PathBuf>,
    /// Group directory name of the donor and the new tag, e.g. `collision_model`.
    #[arg(long)]
    group: Option<String>,
    /// Substring of the donor tag's path. The donor supplies the body (edited
    /// by `--set`) and, for groups bound to Unreal, the binding.
    #[arg(long)]
    from: Option<String>,
    /// The new tag's path without group or extension, e.g.
    /// `objects\characters\marine\marine_clone`.
    #[arg(long)]
    to: Option<String>,
    /// A field to change in the new tag's body, as `path=value`. Repeatable.
    #[arg(long = "set")]
    sets: Vec<String>,
    /// More `--set`s from a file, one `path=value` a line (a physics model
    /// of hundreds of boxes outgrows a command line).
    #[arg(long)]
    set_file: Option<PathBuf>,
    /// Replace a whole block of the new tag with another shipped tag's block
    /// (elements and their wrappers), as `TARGET_PATH=GROUP:TAG:SOURCE_PATH`,
    /// e.g. `object.multiplayer object=weapon:assault_rifle-weapon:item.object.multiplayer object`.
    /// Grafts run before `--set`, so the grafted elements can be edited.
    /// Repeatable.
    #[arg(long = "graft")]
    grafts: Vec<String>,
    /// The Unreal asset the new tag is bound to, as a package path
    /// (`/Game/Blueprints/.../BP_Thing`); default: the donor's. Object groups
    /// and `effect` bind to the Blueprint's class, sound-like groups to the
    /// asset itself.
    #[arg(long)]
    asset_reference: Option<String>,
    /// Directory to write the container triplet into. Default: the Paks folder
    /// itself when `--install-test` is given, else the current directory.
    #[arg(long)]
    out_dir: Option<PathBuf>,
    /// Container base name; `_P` and the extensions are appended. Default
    /// `pakchunk996-MJOLNIRNEW-<leaf>`.
    #[arg(long)]
    name: Option<String>,
    /// Write straight into the game's Paks folder with a stub `.pak` sibling,
    /// ready for the next launch.
    #[arg(long)]
    install_test: bool,
    /// Resize a root block of the new tag to N elements, as `BLOCK=N`:
    /// truncated, or grown by copies of its last element (a physics model's
    /// boxes, one a piece). Runs after `--graft` and before `--set`, so the
    /// copies can be edited. Repeatable.
    #[arg(long = "resize")]
    resizes: Vec<String>,
    /// Keep only the listed elements of a block at any depth, as
    /// `PATH=i,j,...` (in that order; nothing after `=` empties the block),
    /// e.g. `damage info.damage sections[0].instant responses=2`. Runs after
    /// `--graft` and before `--resize`, so a grafted block can be trimmed to
    /// the elements wanted. Repeatable; each runs on the previous one's result.
    #[arg(long = "keep")]
    keeps: Vec<String>,
    /// Replace the donor's body wholesale with this file (a complete tag
    /// payload written by another tool, e.g. an animation graph with a
    /// resource of its own), before any `--graft` or `--set`.
    #[arg(long)]
    payload: Option<PathBuf>,
    /// Measurement aid: overwrite the wrapper's `cooked_header_size` with this
    /// value, to test whether the game reads it.
    #[arg(long, hide = true)]
    cooked_header_size: Option<u32>,
}

pub fn resolve_args(a: &NewTagArgs) -> Result<ResolvedNewTag> {
    let spec: NewTagSpec = match &a.spec_json {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading spec json {}", path.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("parsing spec json {}", path.display()))?
        }
        None => NewTagSpec::default(),
    };

    let group = a
        .group
        .clone()
        .or(spec.group)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .context("--group (or spec_json.group) is required")?;
    let from = a
        .from
        .clone()
        .or(spec.from)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .context("--from (or spec_json.from) is required")?;
    let raw_to = a
        .to
        .clone()
        .or(spec.to)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .context("--to (or spec_json.to) is required")?;

    if raw_to.starts_with('/') || raw_to.starts_with('\\') {
        bail!("--to must not start with '/' or '\\\\': {raw_to:?}");
    }
    if raw_to.contains("..") {
        bail!("--to must not contain '..': {raw_to:?}");
    }
    let to = blam_pack::newtag::normalize_path(&raw_to).map_err(|e| anyhow::anyhow!(e))?;

    let mut sets = spec.sets;
    sets.extend(a.sets.iter().cloned());
    let mut grafts = spec.grafts;
    grafts.extend(a.grafts.iter().cloned());
    let mut keeps = spec.keeps;
    keeps.extend(a.keeps.iter().cloned());
    let mut resizes = spec.resizes;
    resizes.extend(a.resizes.iter().cloned());

    Ok(ResolvedNewTag {
        group,
        from,
        to,
        sets,
        grafts,
        keeps,
        resizes,
        asset_reference: a.asset_reference.clone().or(spec.asset_reference),
        payload: a.payload.clone().or(spec.payload),
        name: a.name.clone().or(spec.name),
    })
}

pub fn run(a: NewTagArgs) -> Result<()> {
    let resolved = resolve_args(&a)?;
    let idx = index::build(&a.src.paks)?;
    let by_group = idx.by_group();
    let entries = by_group
        .get(resolved.group.as_str())
        .with_context(|| format!("unknown group {:?}", resolved.group))?;
    let donor_entry = entries
        .iter()
        .find(|e| e.path.contains(&resolved.from))
        .copied()
        .with_context(|| format!("no {} tag matching {:?}", resolved.group, resolved.from))?;
    let usmap = crate::embedded_usmap()?;

    let original = match &resolved.payload {
        Some(path) => std::fs::read(path).with_context(|| format!("reading {}", path.display()))?,
        None => idx.read(donor_entry, None, &a.src.oodle_roots())?,
    };
    println!("donor    {}", donor_entry.path);
    println!("  body   {} bytes", original.len());

    let mut grafted = original.clone();
    for spec in &resolved.grafts {
        let (target, source) = spec.split_once('=').with_context(|| {
            format!("--graft takes TARGET_PATH=GROUP:TAG:SOURCE_PATH, got {spec:?}")
        })?;
        let mut parts = source.splitn(3, ':');
        let (Some(group), Some(tag), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            bail!("--graft source must be GROUP:TAG:SOURCE_PATH, got {source:?}");
        };
        let from = by_group
            .get(group)
            .and_then(|es| es.iter().find(|e| e.path.contains(tag)))
            .copied()
            .with_context(|| format!("no {group} tag matching {tag:?}"))?;
        let bytes = idx.read(from, None, &a.src.oodle_roots())?;
        let count = {
            let t = TagFile::parse(&bytes, Some(bytes.len()))?;
            let l = t.layout()?;
            let root = t.read_data(&l)?;
            blam_tag::blockedit::find_block(&l, &bytes, &root, path)?
                .block
                .count as usize
        };
        let mut elements = Vec::new();
        let mut wrappers = Vec::new();
        for i in 0..count {
            let (e, w) = blam_tag::blockedit::element_with_wrapper(&bytes, path, i)?;
            elements.extend_from_slice(&e);
            wrappers.push(w);
        }
        grafted = blam_tag::blockedit::replace_nested(
            &grafted,
            &[blam_tag::blockedit::NestedReplace {
                path: target.to_string(),
                count: count as u32,
                elements,
                wrappers: Some(wrappers),
            }],
        )?;
        println!(
            "  graft  {target} <- {count} element(s) of {} {path}",
            from.path
        );
    }
    for spec in &resolved.keeps {
        let (block, list) = spec
            .rsplit_once('=')
            .with_context(|| format!("--keep takes PATH=i,j,..., got {spec:?}"))?;
        let indices = list
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<usize>().with_context(|| format!("--keep index {s:?} in {spec:?}")))
            .collect::<Result<Vec<_>>>()?;
        grafted = blam_tag::blockedit::select(&grafted, &[(block.to_string(), indices.clone())])?;
        println!("  keep   {block}: {indices:?}");
    }
    for spec in &resolved.resizes {
        let (block, n) = spec
            .rsplit_once('=')
            .with_context(|| format!("--resize takes BLOCK=N, got {spec:?}"))?;
        let n: usize = n.trim().parse().with_context(|| format!("--resize count in {spec:?}"))?;
        let count = {
            let t = TagFile::parse(&grafted, Some(grafted.len()))?;
            let l = t.layout()?;
            let root = t.read_data(&l)?;
            blam_tag::blockedit::find_block(&l, &grafted, &root, block)?.block.count as usize
        };
        let op = match n.cmp(&count) {
            std::cmp::Ordering::Less | std::cmp::Ordering::Equal => blam_tag::blockedit::Op::Truncate { keep: n },
            std::cmp::Ordering::Greater if count > 0 => {
                blam_tag::blockedit::Op::CloneAppend { donor: count - 1, copies: n - count }
            }
            _ => bail!("--resize {block}: the block is empty, nothing to copy"),
        };
        grafted = blam_tag::blockedit::resize(&grafted, block, &[op])?.0;
        println!("  resize {block}: {count} -> {n} element(s)");
    }
    let mut sets = resolved.sets.clone();
    if let Some(path) = &a.set_file {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        sets.extend(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from));
    }
    let file = crate::apply_sets(&grafted, &sets)?;
    let tag = TagFile::parse(&file, Some(file.len()))?;
    let l = tag.layout()?;
    let block = tag.read_data(&l)?;
    let payload = tag.data().context("the tag has no bdat section")?;
    if block.consumed != payload.size as usize {
        bail!("the edited tag no longer walks exactly");
    }

    // The donor's wrapper: the Unreal-side facts a body cannot tell us.
    let source = &idx.containers[donor_entry.container];
    let uasset_chunk = source
        .chunks
        .iter()
        .find(|c| c.chunk_id == donor_entry.chunk.chunk_id && c.chunk_type == 1)
        .context("the donor has no package chunk beside its payload")?;
    let donor_uasset = ue_iostore::read_chunk(source, uasset_chunk, None, &a.src.oodle_roots())?;
    let (uasset_meta, ubulk_meta) =
        blam_pack::newtag::donor_chunk_meta(source, donor_entry.chunk.chunk_id)
            .map_err(|e| anyhow::anyhow!(e))?;

    // Only the game's own containers count as "shipped": an earlier run of this
    // command leaves its own indexed container in the Paks folder.
    let to = resolved.to.as_str();
    let new_leaf = format!("{}-{}", to.rsplit('/').next().unwrap_or(to), resolved.group);
    let shipped_has_leaf = entries.iter().any(|e| {
        let container = idx.containers[e.container]
            .utoc_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        !container.contains("MJOLNIR")
            && !container.to_ascii_lowercase().ends_with("_p.utoc")
            && e.path
                .to_ascii_lowercase()
                .contains(&format!("/{}.ubulk", new_leaf.to_ascii_lowercase()))
    });
    ensure!(
        !shipped_has_leaf,
        "a shipped tag already has the leaf {new_leaf:?}"
    );

    // The preload list: every tag the body references that exists in this
    // installation, by four-CC and path.
    let resolve = body_ref_resolver(&idx, &a.src.oodle_roots())?;

    let built_tag = blam_pack::newtag::build(
        &blam_pack::newtag::NewTag {
            group: &resolved.group,
            path: to,
            body: &file,
            donor_uasset: &donor_uasset,
            asset_reference: resolved.asset_reference.as_deref(),
        },
        usmap,
        resolve,
    )
    .map_err(|e| anyhow::anyhow!(e))?;
    let new_pkg = built_tag.package_name.clone();
    let donor_pkg =
        ZenPackage::parse(&donor_uasset).map_err(|e| anyhow::anyhow!("donor package: {e}"))?;
    println!("package  {}\n      -> {new_pkg}", donor_pkg.name());
    println!(
        "  id     {:#018x}  preloads {} tag(s){}",
        ue_iostore::city::package_id(&new_pkg),
        built_tag.preloads,
        if built_tag.dangling > 0 {
            format!(
                ", {} reference(s) point at nothing shipped",
                built_tag.dangling
            )
        } else {
            String::new()
        }
    );
    if let Some(t) = &built_tag.bound {
        println!("  bound  {t}");
    }
    if built_tag.variants > 0 {
        println!("  variants {}", built_tag.variants);
    }

    let mut package = built_tag.package;
    package.uasset_meta = uasset_meta;
    package.ubulk_meta = ubulk_meta;
    if let Some(cooked) = a.cooked_header_size {
        let mut pkg = ZenPackage::parse(&package.uasset).map_err(|e| anyhow::anyhow!("{e}"))?;
        println!(
            "  cooked header size {} -> {cooked} (measurement)",
            pkg.cooked_header_size
        );
        pkg.cooked_header_size = cooked;
        package.uasset = pkg.write();
    }

    let base = resolved
        .name
        .clone()
        .unwrap_or_else(|| format!("pakchunk996-MJOLNIRNEW-{}", new_leaf.replace('-', "_")));
    let built = blam_pack::build_addition(source, &a.src.oodle_roots(), &base, &[package])
        .map_err(|e| anyhow::anyhow!(e))?;

    let out_dir = match (&a.out_dir, a.install_test) {
        (Some(dir), _) => dir.clone(),
        (None, true) => a.src.paks.clone(),
        (None, false) => PathBuf::from("."),
    };
    std::fs::create_dir_all(&out_dir)?;
    let name = format!("{base}_P");
    let utoc = out_dir.join(format!("{name}.utoc"));
    let ucas = out_dir.join(format!("{name}.ucas"));
    let stage = |target: &Path, bytes: &[u8]| -> Result<()> {
        let tmp = target.with_extension("mjolnir-tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, target).with_context(|| {
            format!(
                "installing {} — if the game is running, quit it first",
                target.display()
            )
        })
    };
    stage(&utoc, &built.utoc)?;
    stage(&ucas, &built.ucas)?;
    blam_pack::verify_written(&utoc, &a.src.oodle_roots(), &built.expect)
        .map_err(|e| anyhow::anyhow!(e))?;
    println!("  wrote  {} ({} bytes)", utoc.display(), built.utoc.len());
    println!("  wrote  {} ({} bytes)", ucas.display(), built.ucas.len());
    // A .utoc/.ucas pair never mounts without a .pak sibling.
    let pak = out_dir.join(format!("{name}.pak"));
    std::fs::write(&pak, ue_iostore::pak::stub_for(&name))?;
    println!("  wrote  {} (stub)", pak.display());

    println!(
        "\n  Nothing references {new_leaf} yet. Repoint a shipped tag at `{}:{}` with\n  `mjolnir pack --set`, launch a mission that loads it, then run\n  `mjolnir live tags --filter {}` — the tag table lists it if the game did.",
        tag.header.group.as_str(),
        to.replace('/', "\\"),
        to.rsplit('/').next().unwrap_or(&to)
    );
    if !a.install_test {
        println!("  Install: copy all three files into the game's Paks folder.");
    }
    Ok(())
}

/// Four-CC → group directory name, from the header of the smallest tag of each
/// group the installation ships. Self-contained: no definition file needed.
fn group_directories(idx: &index::Index, oodle: &[PathBuf]) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for (group, entries) in idx.by_group() {
        let Some(smallest) = entries.iter().min_by_key(|e| e.chunk.length) else {
            continue;
        };
        let Ok(bytes) = idx.read(smallest, None, oodle) else {
            continue;
        };
        if let Ok(tag) = TagFile::parse(&bytes, Some(bytes.len())) {
            out.insert(tag.header.group.as_str(), group.to_string());
        }
    }
    Ok(out)
}

/// A resolver from one body reference — four-CC and backslash path — to the
/// package name of the tag it points at in this installation, or `None` when
/// nothing shipped answers. What `blam_pack::newtag::build` wants for the
/// preload list; shared by `new-tag` and the standalone level bake.
pub(crate) fn body_ref_resolver(
    idx: &index::Index,
    oodle: &[PathBuf],
) -> Result<impl Fn(&str, &str) -> Option<String>> {
    let cc_to_group = group_directories(idx, oodle)?;
    let by_lower: HashMap<String, String> = idx
        .containers
        .iter()
        .flat_map(|c| c.files.keys())
        .filter(|p| p.ends_with(".ubulk"))
        .map(|p| {
            let full = p
                .trim_start_matches("../")
                .replace("Meteorite/Content/", "/Game/");
            let full = full.trim_end_matches(".ubulk").to_string();
            (full.to_ascii_lowercase(), full)
        })
        .collect();
    Ok(move |cc: &str, path: &str| -> Option<String> {
        let group = cc_to_group.get(cc)?;
        let want = format!(
            "/game/tags/{}-{group}",
            path.replace('\\', "/").to_ascii_lowercase()
        );
        by_lower.get(&want).cloned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_args() -> NewTagArgs {
        NewTagArgs {
            src: crate::Source {
                paks: PathBuf::from("paks"),
                oodle: None,
            },
            spec_json: None,
            group: None,
            from: None,
            to: None,
            sets: Vec::new(),
            set_file: None,
            grafts: Vec::new(),
            asset_reference: None,
            out_dir: None,
            name: None,
            install_test: false,
            resizes: Vec::new(),
            keeps: Vec::new(),
            payload: None,
            cooked_header_size: None,
        }
    }

    #[test]
    fn spec_json_resolves_and_cli_flags_override() {
        let dir = std::env::temp_dir().join(format!("mjolnir_newtag_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec_path = dir.join("spec.json");
        let spec = NewTagSpec {
            group: Some("vehicle".into()),
            from: Some("warthog/warthog-vehicle".into()),
            to: Some(r"objects\custom\my_hog".into()),
            sets: vec!["unit.object.bounding radius=1.5".into()],
            grafts: vec!["a=b:c:d".into()],
            keeps: vec!["seats=0".into()],
            resizes: vec!["widgets=1".into()],
            asset_reference: Some("/Game/BP_Spec".into()),
            payload: Some(PathBuf::from("spec_payload.bin")),
            name: Some("pakchunk996-SPEC".into()),
        };
        std::fs::write(&spec_path, serde_json::to_string_pretty(&spec).unwrap()).unwrap();

        let mut args = base_args();
        args.spec_json = Some(spec_path);
        args.to = Some("objects/custom/override_hog".into());
        args.sets = vec!["unit.object.bounding radius=2.0".into()];
        args.asset_reference = Some("/Game/BP_Cli".into());

        let resolved = resolve_args(&args).unwrap();
        assert_eq!(resolved.group, "vehicle");
        assert_eq!(resolved.from, "warthog/warthog-vehicle");
        assert_eq!(resolved.to, "objects/custom/override_hog");
        assert_eq!(
            resolved.sets,
            vec![
                "unit.object.bounding radius=1.5",
                "unit.object.bounding radius=2.0"
            ]
        );
        assert_eq!(resolved.grafts, vec!["a=b:c:d"]);
        assert_eq!(resolved.keeps, vec!["seats=0"]);
        assert_eq!(resolved.resizes, vec!["widgets=1"]);
        assert_eq!(resolved.asset_reference.as_deref(), Some("/Game/BP_Cli"));
        assert_eq!(resolved.payload, Some(PathBuf::from("spec_payload.bin")));
        assert_eq!(resolved.name.as_deref(), Some("pakchunk996-SPEC"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_args_rejects_missing_and_traversal_paths() {
        let missing = base_args();
        assert!(resolve_args(&missing).is_err());

        for bad_to in [
            "../evil",
            "objects/../evil",
            "/objects/custom/foo",
            r"\objects\custom\foo",
        ] {
            let mut args = base_args();
            args.group = Some("weapon".into());
            args.from = Some("assault_rifle".into());
            args.to = Some(bad_to.into());
            assert!(resolve_args(&args).is_err(), "should reject {bad_to:?}");
        }

        let mut ok_args = base_args();
        ok_args.group = Some("weapon".into());
        ok_args.from = Some("assault_rifle".into());
        ok_args.to = Some(r"objects\custom\br".into());
        assert_eq!(resolve_args(&ok_args).unwrap().to, "objects/custom/br");
    }
}
