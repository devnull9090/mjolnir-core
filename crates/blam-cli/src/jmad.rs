//! `mjolnir jmad`: read, verify and rewrite animation graphs on disk.
//!
//! Works on extracted tag files, so nothing here needs the paks. A rewritten
//! graph goes into the game through `mjolnir new-tag --payload`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use blam_jmad::clip::Channel;
use blam_jmad::member::{set_bits, Member, SEGMENTS};
use blam_jmad::retarget::{retarget_into_graph, RetargetOptions, StagedAnimationInput};
use blam_jmad::{child, rewrite, Clip, Graph, Skeleton, Spec};
use clap::{Args, Subcommand};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Args)]
pub struct JmadArgs {
    #[command(subcommand)]
    command: JmadCommand,
}

#[derive(Subcommand)]
enum JmadCommand {
    /// Print a graph's skeleton size, animations and how each is stored.
    Info {
        /// A `.model_animation_graph` file.
        file: PathBuf,
        /// List every node too.
        #[arg(long)]
        nodes: bool,
    },
    /// Decode every member of the graphs under a path and write each file
    /// back, requiring identical bytes.
    Roundtrip {
        /// A graph, or a directory searched for them.
        path: PathBuf,
    },
    /// Rewrite a graph for another skeleton, from a JSON spec (see
    /// docs/jmad_format.md). The output is a payload for `new-tag --payload`.
    Rewrite {
        /// The donor `.model_animation_graph` file.
        file: PathBuf,
        /// The JSON spec.
        #[arg(long)]
        spec: PathBuf,
        /// Where to write the payload.
        #[arg(long)]
        out: PathBuf,
    },
    /// Cut a graph down to the animations named, over a parent that supplies
    /// the rest (docs/jmad_format.md). The output is a payload for
    /// `new-tag --payload`.
    Child {
        /// The full `.model_animation_graph` file.
        file: PathBuf,
        /// The parent graph's tag path.
        #[arg(long)]
        parent: String,
        /// An animation to keep: its row, or the row of the mode it moved
        /// with. Repeatable.
        #[arg(long = "animation", required_unless_present = "modes")]
        animations: Vec<String>,
        /// A mode to carry whole under a new label, as DONOR=NEW, leaving the
        /// donor's label to the parent. Repeatable.
        #[arg(long = "mode", value_parser = mode_pair)]
        modes: Vec<(String, String)>,
        /// Keep every member of a resource group in use, not only the kept
        /// animations' own.
        #[arg(long)]
        whole_groups: bool,
        /// Where to write the payload.
        #[arg(long)]
        out: PathBuf,
    },
    /// Write a graph's skeleton and the decoded frames of named animations as
    /// JSON, for tools that pose against it.
    Frames {
        /// A `.model_animation_graph` file.
        file: PathBuf,
        /// An animation to include. Repeatable.
        #[arg(long = "animation", required = true)]
        animations: Vec<String>,
        /// Where to write the JSON.
        #[arg(long)]
        out: PathBuf,
    },
    /// Compare two graphs: every member, and the tag outside its resources.
    Diff {
        /// The donor.
        a: PathBuf,
        /// The rewrite.
        b: PathBuf,
    },
    /// Retarget staged skeleton/animation JSON onto a donor animation graph.
    Retarget {
        /// The donor `.model_animation_graph` file.
        file: PathBuf,
        /// Staged animation input JSON (`StagedAnimationInput`).
        #[arg(long)]
        input: PathBuf,
        /// Where to write the retargeted `.model_animation_graph` payload.
        #[arg(long)]
        out: PathBuf,
        /// Optional retarget options JSON (`RetargetOptions`: rename_map, clip_map, ...).
        #[arg(long)]
        map_json: Option<PathBuf>,
        /// Optional path to write the `RetargetReport` JSON.
        #[arg(long)]
        report: Option<PathBuf>,
        /// Add missing source skeleton joints into the rewritten graph.
        #[arg(long)]
        add_nodes: bool,
        /// Re-encode every animation member in codecs 1, 2 and 3.
        #[arg(long)]
        reencode: bool,
    },
}

pub fn run(a: JmadArgs) -> Result<()> {
    match a.command {
        JmadCommand::Info { file, nodes } => info(&file, nodes),
        JmadCommand::Roundtrip { path } => roundtrip(&path),
        JmadCommand::Rewrite { file, spec, out } => rewrite_file(&file, &spec, &out),
        JmadCommand::Child {
            file,
            parent,
            animations,
            modes,
            whole_groups,
            out,
        } => child_file(&file, &parent, &animations, &modes, whole_groups, &out),
        JmadCommand::Frames {
            file,
            animations,
            out,
        } => frames(&file, &animations, &out),
        JmadCommand::Diff { a, b } => diff(&a, &b),
        JmadCommand::Retarget {
            file,
            input,
            out,
            map_json,
            report,
            add_nodes,
            reencode,
        } => retarget(
            &file,
            &input,
            &out,
            map_json.as_deref(),
            report.as_deref(),
            add_nodes,
            reencode,
        ),
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))
}

fn info(file: &Path, list_nodes: bool) -> Result<()> {
    let bytes = read(file)?;
    let g = Graph::read(&bytes)?;
    println!("{}", file.display());
    println!(
        "  {} nodes, {} animations, {} resource groups",
        g.nodes.len(),
        g.animations.len(),
        g.groups.len()
    );
    if list_nodes {
        for (i, n) in g.nodes.iter().enumerate() {
            let parent = n.parent.map_or("-".to_string(), |p| p.to_string());
            println!("  node {i:3} parent {parent:>3}  {}", n.name);
        }
    }
    for a in &g.animations {
        let Some(d) = &a.data else {
            println!("  {:40} (in another graph)", a.name);
            continue;
        };
        let Some(m) = g.member(d) else {
            println!("  {:40} (no member {}.{})", a.name, d.group, d.member);
            continue;
        };
        let moving = set_bits(&m.animated_flags.rotation).len();
        let opaque = m.opaque_segments();
        println!(
            "  {:40} group {:3}.{:<3} kind {} frames {:4} nodes {:3} codec {} rotating {:3} other segments {:?}",
            a.name,
            d.group,
            d.member,
            d.kind,
            d.frames,
            d.nodes,
            m.animated.codec(),
            moving,
            opaque
        );
    }
    Ok(())
}

fn find_graphs(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if path.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    for e in std::fs::read_dir(path).with_context(|| format!("cannot read {}", path.display()))? {
        let p = e?.path();
        if p.is_dir() {
            find_graphs(&p, out)?;
        } else if p.extension().is_some_and(|x| x == "model_animation_graph") {
            out.push(p);
        }
    }
    Ok(())
}

fn roundtrip(path: &Path) -> Result<()> {
    let mut files = Vec::new();
    find_graphs(path, &mut files)?;
    files.sort();
    let mut slots: BTreeMap<(u8, bool), usize> = BTreeMap::new();
    let mut segments: BTreeMap<usize, usize> = BTreeMap::new();
    let (mut members, mut bytes_total, mut stable, mut undecoded) =
        (0usize, 0usize, 0usize, 0usize);
    let mut failed = Vec::new();
    for p in &files {
        let file = read(p)?;
        bytes_total += file.len();
        let g = match Graph::read(&file) {
            Ok(g) => g,
            Err(e) => {
                failed.push(format!("{}: {e}", p.display()));
                continue;
            }
        };
        if g.write_resources(&file)? != file {
            failed.push(format!("{}: bytes differ", p.display()));
        }
        let parents = g.parents();
        let defaults = g.defaults();
        let skeleton = Skeleton {
            parents: &parents,
            defaults: &defaults,
        };
        for m in g.groups.iter().flatten().flat_map(|group| &group.members) {
            members += 1;
            let decoded = matches!(m.animated, blam_jmad::member::Animated::Frames(_));
            *slots.entry((m.animated.codec(), decoded)).or_default() += 1;
            for s in m.opaque_segments() {
                *segments.entry(s).or_default() += 1;
            }
            let Ok(clip) = Clip::read(m) else {
                undecoded += 1;
                continue;
            };
            // Encoding what was decoded, decoding that and encoding again
            // must not move a byte.
            let once = clip.write(skeleton, true, m.data_tail)?;
            let again = Clip::read(&once)?.write(skeleton, true, m.data_tail)?;
            if once.write() == again.write() {
                stable += 1;
            } else {
                failed.push(format!(
                    "{}: a member's encoding is not stable",
                    p.display()
                ));
            }
        }
    }
    println!(
        "{} files, {bytes_total} bytes, {members} members",
        files.len()
    );
    for ((codec, decoded), count) in &slots {
        let how = if *decoded {
            "decoded and re-encoded"
        } else {
            "carried as bytes"
        };
        println!("  compressed slot, codec {codec}: {count} ({how})");
    }
    println!("  segments carried as bytes: {segments:?}");
    println!("  re-encode stable: {stable} of {members}; no decodable frames: {undecoded}");
    if !failed.is_empty() {
        for f in failed.iter().take(20) {
            eprintln!("{f}");
        }
        bail!("{} failures", failed.len());
    }
    println!("every file came back byte for byte");
    Ok(())
}

/// `DONOR=NEW`, for `--mode`.
fn mode_pair(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((donor, label)) if !donor.is_empty() && !label.is_empty() => {
            Ok((donor.to_string(), label.to_string()))
        }
        _ => Err(format!("{text:?} is not DONOR=NEW")),
    }
}

fn child_file(
    file: &Path,
    parent: &str,
    names: &[String],
    modes: &[(String, String)],
    whole_groups: bool,
    out: &Path,
) -> Result<()> {
    let bytes = read(file)?;
    let made = child(&bytes, parent, names, modes, whole_groups)?;

    // Accept only what our own reader gets back, with each member untouched.
    let full = Graph::read(&bytes)?;
    let g = Graph::read(&made.file).context("the child does not read back")?;
    if g.write_resources(&made.file)? != made.file {
        bail!("the child is not stable through the reader");
    }
    for name in names.iter().chain(g.animations.iter().map(|a| &a.name)) {
        let member = |graph: &'_ Graph| -> Option<Member> {
            let a = graph.animations.iter().find(|a| a.name == *name)?;
            graph.member(a.data.as_ref()?).cloned()
        };
        let (a, b) = (member(&full), member(&g));
        if a.is_none() || a != b {
            bail!("{name} did not come through unchanged");
        }
    }
    std::fs::write(out, &made.file).with_context(|| format!("cannot write {}", out.display()))?;
    println!(
        "{} animations -> {}, {} resource groups -> {}",
        full.animations.len(),
        g.animations.len(),
        full.groups.len(),
        g.groups.len()
    );
    for row in &made.rows {
        println!("  row  {row}");
    }
    for row in &made.left_to_parent {
        println!("  left to the parent, which plays its own frames: {row}");
    }
    for what in &made.cleared {
        println!("  cleared {what}");
    }
    if made.overlay_groups != 0 {
        println!(
            "  own overlay groups {}, blend screens {}",
            made.overlay_groups, made.blend_screens
        );
    }
    println!(
        "  payload {} bytes, from {} -> {}",
        made.file.len(),
        bytes.len(),
        out.display()
    );
    Ok(())
}

fn rewrite_file(file: &Path, spec: &Path, out: &Path) -> Result<()> {
    let bytes = read(file)?;
    let text =
        std::fs::read_to_string(spec).with_context(|| format!("cannot read {}", spec.display()))?;
    let spec: Spec = serde_json::from_str(&text)
        .with_context(|| format!("{} is not a jmad spec", spec.display()))?;
    let donor = Graph::read(&bytes)?;
    let plan = spec.resolve(&donor)?;
    let written = rewrite(&bytes, &plan)?;

    // Accept only what our own reader gets back, unchanged, at the new size.
    let g = Graph::read(&written).context("the rewritten graph does not read back")?;
    if g.write_resources(&written)? != written {
        bail!("the rewritten graph is not stable through the reader");
    }
    for a in &g.animations {
        if let Some(d) = &a.data {
            if d.nodes as usize != g.nodes.len() {
                bail!(
                    "{} has {} nodes in a skeleton of {}",
                    a.name,
                    d.nodes,
                    g.nodes.len()
                );
            }
        }
    }
    std::fs::write(out, &written).with_context(|| format!("cannot write {}", out.display()))?;
    println!(
        "{} nodes -> {} nodes, {} animations edited",
        donor.nodes.len(),
        g.nodes.len(),
        plan.edits.len()
    );
    println!("  payload {} bytes -> {}", written.len(), out.display());
    Ok(())
}

fn channel_json<T: Serialize>(c: &Channel<T>) -> Value {
    match c {
        Channel::Absent => Value::Null,
        Channel::Static(v) => json!({ "static": v }),
        Channel::Animated(v) => json!({ "each": v }),
    }
}

fn frames(file: &Path, names: &[String], out: &Path) -> Result<()> {
    let bytes = read(file)?;
    let g = Graph::read(&bytes)?;
    let nodes: Vec<Value> = g
        .nodes
        .iter()
        .map(|n| {
            json!({
                "name": n.name,
                "parent": n.parent,
                "default": {
                    "rotation": n.default.rotation,
                    "translation": n.default.translation,
                    "scale": n.default.scale,
                },
            })
        })
        .collect();
    let mut animations = serde_json::Map::new();
    for name in names {
        let found = g.animations.iter().find(|a| &a.name == name);
        let data = found
            .and_then(|a| a.data.as_ref())
            .with_context(|| format!("no animation {name} with frames of its own"))?;
        let m = g
            .member(data)
            .with_context(|| format!("{name}: no member {}.{}", data.group, data.member))?;
        let clip = Clip::read(m)?;
        let tracks: Vec<Value> = clip
            .nodes
            .iter()
            .map(|t| {
                json!({
                    "rotation": channel_json(&t.rotation),
                    "translation": channel_json(&t.translation),
                    "scale": channel_json(&t.scale),
                })
            })
            .collect();
        animations.insert(
            name.clone(),
            json!({
                "frames": clip.frames,
                "kind": data.kind,
                "object_space": m.object_space.is_some(),
                "segments": m.opaque_segments(),
                "tracks": tracks,
            }),
        );
    }
    let text = serde_json::to_string(&json!({ "nodes": nodes, "animations": animations }))?;
    std::fs::write(out, text).with_context(|| format!("cannot write {}", out.display()))?;
    println!("{} animations -> {}", names.len(), out.display());
    Ok(())
}

/// The sizes of the segments that differ between two members' blobs.
fn segment_changes(a: &Member, b: &Member) -> Vec<String> {
    let parts = |m: &Member| {
        let (record, blob) = m.write();
        let mut at = 0;
        (0..SEGMENTS)
            .map(|i| {
                let size = u32::from_le_bytes(record[12 + 4 * i..16 + 4 * i].try_into().unwrap());
                let part = blob[at..at + size as usize].to_vec();
                at += size as usize;
                part
            })
            .collect::<Vec<_>>()
    };
    let (pa, pb) = (parts(a), parts(b));
    (0..SEGMENTS)
        .filter(|&i| pa[i] != pb[i])
        .map(|i| format!("{i}: {} -> {}", pa[i].len(), pb[i].len()))
        .collect()
}

fn diff(a: &Path, b: &Path) -> Result<()> {
    let (fa, fb) = (read(a)?, read(b)?);
    let (ga, gb) = (Graph::read(&fa)?, Graph::read(&fb)?);
    if ga.groups.len() != gb.groups.len() {
        bail!(
            "{} and {} resource groups",
            ga.groups.len(),
            gb.groups.len()
        );
    }
    let (mut same, mut changed) = (0usize, 0usize);
    for (gi, (x, y)) in ga.groups.iter().zip(&gb.groups).enumerate() {
        let (Some(x), Some(y)) = (x, y) else {
            if x.is_some() != y.is_some() {
                println!("group {gi}: a resource on one side only");
                changed += 1;
            }
            continue;
        };
        if x.members.len() != y.members.len() {
            bail!(
                "group {gi}: {} and {} members",
                x.members.len(),
                y.members.len()
            );
        }
        for (mi, (p, q)) in x.members.iter().zip(&y.members).enumerate() {
            if p.write() == q.write() {
                same += 1;
                continue;
            }
            changed += 1;
            let name = ga
                .animations
                .iter()
                .find(|n| n.data.is_some_and(|d| d.group == gi && d.member == mi))
                .map_or("<no animation>", |n| n.name.as_str());
            println!(
                "member {gi}.{mi} {name}: segments {}",
                segment_changes(p, q).join(", ")
            );
        }
    }
    println!("{same} members identical, {changed} changed");
    // With a's resources put into b, what is left is the tag around them.
    let outside = ga.write_resources(&fb)? == fa;
    println!(
        "tag outside the resources: {}",
        if outside { "identical" } else { "differs" }
    );
    Ok(())
}

fn retarget(
    file: &Path,
    input: &Path,
    out: &Path,
    map_json: Option<&Path>,
    report: Option<&Path>,
    add_nodes: bool,
    reencode: bool,
) -> Result<()> {
    let bytes = read(file)?;
    let input_text = std::fs::read_to_string(input)
        .with_context(|| format!("cannot read {}", input.display()))?;
    let staged: StagedAnimationInput = serde_json::from_str(&input_text)
        .with_context(|| format!("{} is not a staged animation input JSON", input.display()))?;

    let mut opts: RetargetOptions = match map_json {
        Some(path) => {
            let map_text = std::fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            serde_json::from_str(&map_text)
                .with_context(|| format!("{} is not a retarget options JSON", path.display()))?
        }
        None => RetargetOptions::default(),
    };
    if add_nodes {
        opts.add_missing_source_nodes = true;
    }
    if reencode {
        opts.reencode_all = true;
    }

    let (written, rep) = retarget_into_graph(&bytes, &staged, &opts)?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(out, &written).with_context(|| format!("cannot write {}", out.display()))?;
    if let Some(report_path) = report {
        if let Some(parent) = report_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(&rep)?;
        std::fs::write(report_path, json)
            .with_context(|| format!("cannot write {}", report_path.display()))?;
    }
    println!(
        "retargeted {} matched, {} added, {} clip(s), roundtrip_verified={}",
        rep.matched_nodes.len(),
        rep.added_nodes.len(),
        rep.retargeted_clips.len(),
        rep.roundtrip_verified
    );
    println!("  payload {} bytes -> {}", written.len(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use blam_jmad::clip::{Pose, Track};
    use blam_jmad::retarget::RetargetReport;
    use blam_jmad::resource::Group;
    use blam_tag::write::raw_section;
    use clap::Parser;

    #[derive(Parser)]
    struct TestCli {
        #[command(flatten)]
        jmad: JmadArgs,
    }

    fn words(ws: &[u32]) -> Vec<u8> {
        ws.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    fn struct_record(name_offset: u32, first_field: u32) -> Vec<u8> {
        let mut out = vec![0u8; 16];
        out.extend_from_slice(&name_offset.to_le_bytes());
        out.extend_from_slice(&first_field.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out
    }

    fn synth_donor_jmad() -> Vec<u8> {
        let names = [
            "terminator X",
            "struct",
            "block",
            "string id",
            "pad",
            "long integer",
            "pageable resource",
            "definitions",
            "run time data",
            "tag resource groups",
            "arm pad",
            "skeleton nodes",
            "additional node data",
            "node usage",
            "node masks",
            "ik chains",
            "animations",
            "inheritence list",
            "new inheritance list",
            "name",
            "body",
            "shared animation data",
            "object-space parent nodes",
            "foot tracking",
            "object space offset nodes",
            "forward-invert kinetic anchor nodes",
            "reference_count",
            "resource",
        ];
        let mut blob = Vec::new();
        let mut at = Vec::new();
        for n in names {
            at.push(blob.len() as u32);
            blob.extend_from_slice(n.as_bytes());
            blob.push(0);
        }
        let tgft = words(&[
            at[0], 0, 0, at[1], 0, 1, at[2], 12, 1, at[3], 4, 0, at[4], 0, 0, at[5], 4, 0,
            at[6], 8, 0,
        ]);
        let gras = words(&[
            at[7], 1, 1, at[12], 2, 2, at[8], 1, 2, at[9], 2, 0, at[10], 4, 400, 0, 0, 0,
            at[11], 2, 1, at[13], 2, 3, at[14], 2, 4, at[15], 2, 5, at[16], 2, 6, 0, 0, 0,
            at[17], 2, 7, at[18], 2, 8, 0, 0, 0,
            at[26], 5, 0, at[27], 6, 0, 0, 0, 0,
            at[19], 3, 0, at[20], 4, 36, 0, 0, 0,
            at[19], 3, 0, at[20], 4, 56, 0, 0, 0,
            at[20], 4, 4, 0, 0, 0,
            at[19], 3, 0, at[21], 2, 9, 0, 0, 0,
            at[20], 4, 40, at[22], 2, 10, at[23], 2, 11, at[24], 2, 12, at[25], 2, 13, 0, 0, 0,
        ]);
        let blv2 = words(&[
            at[9], 64, 3, at[11], 255, 4, at[12], 255, 5, at[13], 255, 6, at[14], 255, 6,
            at[15], 255, 6, at[16], 255, 7, at[17], 255, 6, at[18], 255, 6, at[21], 1, 8,
            at[22], 255, 6, at[23], 255, 6, at[24], 255, 6, at[25], 255, 6,
        ]);
        let mut stv4 = Vec::new();
        for first in [0u32, 6, 12, 15, 18, 21, 24, 26, 29] {
            stv4.extend_from_slice(&struct_record(0, first));
        }
        let mut tgly = raw_section("str*", 0, &blob);
        tgly.extend_from_slice(&raw_section("sz+x", 0, &[]));
        tgly.extend_from_slice(&raw_section("tgft", 0, &tgft));
        tgly.extend_from_slice(&raw_section("gras", 0, &gras));
        tgly.extend_from_slice(&raw_section("blv2", 0, &blv2));
        tgly.extend_from_slice(&raw_section("stv4", 0, &stv4));
        let mut blay_content = vec![0u8; 0x4C];
        blay_content.extend_from_slice(&raw_section("tgly", 4, &tgly));
        let blay = raw_section("blay", 2, &blay_content);

        let block_with = |count: u32, flags: u32, elems: &[u8], wraps: &[u8]| -> Vec<u8> {
            let mut c = words(&[count, flags]);
            c.extend_from_slice(elems);
            c.extend_from_slice(wraps);
            raw_section("tgbl", 0, &c)
        };
        let empty_block = || block_with(0, 1, &[], &[]);

        let node_defs: [(&str, i16, i16, i16); 2] = [("root", -1, 1, -1), ("chassis", 0, -1, -1)];
        let (mut skel_elems, mut skel_wraps, mut extra_elems, mut extra_wraps) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (name, parent, first_child, next_sibling) in node_defs {
            let mut e = vec![0u8; 40];
            e[4..6].copy_from_slice(&next_sibling.to_le_bytes());
            e[6..8].copy_from_slice(&first_child.to_le_bytes());
            e[8..10].copy_from_slice(&parent.to_le_bytes());
            e[10] = 1;
            skel_elems.extend_from_slice(&e);
            let name_sec = raw_section("tgsi", 0, name.as_bytes());
            skel_wraps.extend_from_slice(&raw_section("tgst", name_sec.len() as u32, &name_sec));

            let mut x = vec![0u8; 60];
            x[16..20].copy_from_slice(&1.0f32.to_le_bytes());
            x[32..36].copy_from_slice(&1.0f32.to_le_bytes());
            extra_elems.extend_from_slice(&x);
            extra_wraps.extend_from_slice(&raw_section("tgst", name_sec.len() as u32, &name_sec));
        }

        let parents = [None, Some(0)];
        let defaults = [Pose::IDENTITY; 2];
        let skel = Skeleton {
            parents: &parents,
            defaults: &defaults,
        };
        let tail = [0x10, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0];
        let clip = Clip::new(2, vec![Track::ABSENT, Track::holding(Pose::IDENTITY)]);
        let mut lead = vec![];
        lead.extend_from_slice(&1u32.to_le_bytes());
        lead.extend_from_slice(&0u64.to_le_bytes());
        let group = Group {
            lead,
            members: vec![clip.write(skel, true, tail).unwrap()],
        };

        let mut ae = vec![0u8; 16];
        ae[4..8].copy_from_slice(&1u32.to_le_bytes());
        let mut shared_e = vec![0u8; 88];
        shared_e[0] = 2;
        shared_e[2..4].copy_from_slice(&2i16.to_le_bytes());
        shared_e[4] = 1;
        let mut shared_wrap_inner = Vec::new();
        for _ in 0..4 {
            shared_wrap_inner.extend_from_slice(&empty_block());
        }
        let shared_wrap = raw_section("tgst", shared_wrap_inner.len() as u32, &shared_wrap_inner);
        let shared_block = block_with(1, 0, &shared_e, &shared_wrap);
        let mut aw_inner = raw_section("tgsi", 0, b"any:idle");
        aw_inner.extend_from_slice(&shared_block);
        let anim_wrap = raw_section("tgst", aw_inner.len() as u32, &aw_inner);

        let mut def_inner = Vec::new();
        def_inner.extend_from_slice(&block_with(2, 0, &skel_elems, &skel_wraps));
        def_inner.extend_from_slice(&empty_block());
        def_inner.extend_from_slice(&empty_block());
        def_inner.extend_from_slice(&empty_block());
        def_inner.extend_from_slice(&block_with(1, 0, &ae, &anim_wrap));
        let def_tgst = raw_section("tgst", def_inner.len() as u32, &def_inner);

        let extra_tgbl = block_with(2, 0, &extra_elems, &extra_wraps);
        let mut rt_inner = Vec::new();
        rt_inner.extend_from_slice(&empty_block());
        rt_inner.extend_from_slice(&empty_block());
        let rt_tgst = raw_section("tgst", rt_inner.len() as u32, &rt_inner);

        let mut grp_elem = vec![0u8; 12];
        grp_elem[0..4].copy_from_slice(&1u32.to_le_bytes());
        let res_sec = raw_section("tgrc", 0, &group.write());
        let grp_wrap = raw_section("tgst", res_sec.len() as u32, &res_sec);
        let grp_block = block_with(1, 0, &grp_elem, &grp_wrap);

        let mut root_inner = Vec::new();
        root_inner.extend_from_slice(&def_tgst);
        root_inner.extend_from_slice(&extra_tgbl);
        root_inner.extend_from_slice(&rt_tgst);
        root_inner.extend_from_slice(&grp_block);
        let root_tgbl = block_with(
            1,
            0,
            &vec![0u8; 60 + 12 + 24 + 12 + 400],
            &raw_section("tgst", root_inner.len() as u32, &root_inner),
        );
        let mut body = blay;
        body.extend_from_slice(&raw_section("bdat", 1, &root_tgbl));

        let mut file = vec![0u8; 0x4C];
        file[0x30..0x34].copy_from_slice(&u32::from_le_bytes(*b"damj").to_le_bytes());
        file[0x34..0x38].copy_from_slice(&1u32.to_le_bytes());
        file[0x38..0x3C].copy_from_slice(&1u32.to_le_bytes());
        file[0x3C..0x40].copy_from_slice(b"MALB");
        file[0x40..0x44].copy_from_slice(b"!gat");
        file[0x48..0x4C].copy_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(&body);
        file
    }

    #[test]
    fn parses_retarget_subcommand_flags() {
        let parsed = TestCli::try_parse_from([
            "mjolnir",
            "retarget",
            "donor.model_animation_graph",
            "--input",
            "staged.json",
            "--out",
            "out.jmad",
            "--map-json",
            "map.json",
            "--report",
            "report.json",
            "--add-nodes",
            "--reencode",
        ])
        .unwrap();
        match parsed.jmad.command {
            JmadCommand::Retarget {
                file,
                input,
                out,
                map_json,
                report,
                add_nodes,
                reencode,
            } => {
                assert_eq!(file, PathBuf::from("donor.model_animation_graph"));
                assert_eq!(input, PathBuf::from("staged.json"));
                assert_eq!(out, PathBuf::from("out.jmad"));
                assert_eq!(map_json, Some(PathBuf::from("map.json")));
                assert_eq!(report, Some(PathBuf::from("report.json")));
                assert!(add_nodes);
                assert!(reencode);
            }
            _ => panic!("expected Retarget command"),
        }
    }

    #[test]
    fn retarget_helper_writes_verified_graph_and_report() {
        let dir = std::env::temp_dir().join(format!("mjolnir_jmad_retarget_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let donor_path = dir.join("donor.jmad");
        let input_path = dir.join("input.json");
        let map_path = dir.join("map.json");
        let out_path = dir.join("out.jmad");
        let report_path = dir.join("report.json");

        std::fs::write(&donor_path, synth_donor_jmad()).unwrap();
        std::fs::write(
            &input_path,
            r#"{
              "source_game": "h1",
              "skeleton": [
                {"name": "Bip01 Pelvis", "parent": null},
                {"name": "frame hull", "parent": "Bip01 Pelvis"},
                {"name": "turret_mount", "parent": "frame hull", "translation": [0.0, 0.0, 0.5]}
              ],
              "clips": [{
                "name": "idle",
                "frames": 3,
                "nodes": {
                  "turret_mount": { "rotation": [[0,0,0,1], [0,0,0.3826834,0.9238795], [0,0,0.7071068,0.7071068]] }
                }
              }]
            }"#,
        )
        .unwrap();
        std::fs::write(&map_path, r#"{"clip_map": {"idle": "any:idle"}}"#).unwrap();

        retarget(
            &donor_path,
            &input_path,
            &out_path,
            Some(&map_path),
            Some(&report_path),
            true,
            false,
        )
        .unwrap();

        let out_graph = Graph::read(&std::fs::read(&out_path).unwrap()).unwrap();
        assert_eq!(out_graph.nodes.len(), 3);
        assert_eq!(out_graph.nodes[2].name, "turret_mount");
        let rep: RetargetReport =
            serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
        assert!(rep.roundtrip_verified);
        assert_eq!(rep.added_nodes, vec!["turret_mount".to_string()]);
        assert_eq!(rep.retargeted_clips, vec!["any:idle".to_string()]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
