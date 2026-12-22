//! `mjolnir texture` — inspect, export and swap cooked textures.
//!
//! A swap re-encodes the replacement image at the shipped texture's own
//! dimensions and pixel format, which lands on a payload of exactly the
//! shipped byte size. Nothing in the metadata has to move, so the override
//! container carries one chunk: the `.ubulk`. See `docs/texture_swapping.md`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use anyhow::{Context, Result};
use clap::{Args, Subcommand, ValueEnum};
use ue_iostore::{ChunkEntry, Container};
use ue_texture::encode::Image;

use crate::Source;

#[derive(Args)]
pub struct TextureArgs {
    #[command(subcommand)]
    pub command: TextureCommand,
}

#[derive(Subcommand)]
pub enum TextureCommand {
    /// List cooked textures, with their format and dimensions.
    List(ListArgs),
    /// Print one texture's cooked layout in full.
    Info(OneArgs),
    /// Write textures out, one or many: a mip as PNG or TIFF, or the whole
    /// chain as DDS.
    Export(ExportArgs),
    /// Build an override container that replaces a texture's pixels.
    Swap(SwapArgs),
}

#[derive(Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub src: Source,
    /// Only list assets whose path contains this, case-insensitively.
    #[arg(long)]
    pub filter: Option<String>,
    /// Read every match's header to report its real format and size. Slower,
    /// because it decompresses each export.
    #[arg(long)]
    pub detail: bool,
}

#[derive(Args)]
pub struct OneArgs {
    #[command(flatten)]
    pub src: Source,
    /// Substring of the asset path, e.g. `assaultrifle_default_D`.
    #[arg(long)]
    pub asset: String,
}

#[derive(Args)]
pub struct ExportArgs {
    #[command(flatten)]
    pub src: Source,
    /// Export one texture: a substring of its asset path that matches nothing
    /// else, e.g. `assaultrifle_default_D`.
    #[arg(long, requires = "out", required_unless_present = "out_dir")]
    pub asset: Option<String>,
    /// File to write for `--asset`. The extension picks the format: `.png` or
    /// `.tif` decode one mip to RGBA; `.dds` keeps the cooked pixel format and
    /// writes the whole mip chain, no re-encoding.
    #[arg(long, requires = "asset")]
    pub out: Option<PathBuf>,
    /// Export many textures into this directory, in the game's own folder
    /// layout. Takes every texture unless `--filter` narrows it.
    #[arg(long, conflicts_with_all = ["asset", "out"])]
    pub out_dir: Option<PathBuf>,
    /// With `--out-dir`: only textures whose path contains this,
    /// case-insensitively.
    #[arg(long, requires = "out_dir", conflicts_with_all = ["asset", "out"])]
    pub filter: Option<String>,
    /// With `--out-dir`: the format to write.
    #[arg(long, value_enum, default_value_t = Format::Png, conflicts_with = "out")]
    pub format: Format,
    /// Which mip to export for PNG and TIFF; 0 is the largest. A DDS always
    /// carries every mip.
    #[arg(long, default_value_t = 0)]
    pub mip: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Png,
    Tif,
    Dds,
}

impl Format {
    /// The format a file name asks for; anything unrecognised is a PNG.
    fn of(path: &Path) -> Format {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
        match ext.to_ascii_lowercase().as_str() {
            "dds" => Format::Dds,
            "tif" | "tiff" => Format::Tif,
            _ => Format::Png,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Tif => "tif",
            Format::Dds => "dds",
        }
    }
}

#[derive(Args)]
pub struct SwapArgs {
    #[command(flatten)]
    pub one: OneArgs,
    /// The replacement image. Resampled to the shipped texture's dimensions,
    /// so it does not have to match them.
    #[arg(long)]
    pub image: PathBuf,
    /// Directory to write the container into — the game's `Paks` folder to
    /// install it directly.
    #[arg(long)]
    pub out_dir: PathBuf,
    /// Container base name; `.utoc` and `.ucas` are appended.
    ///
    /// The `_P` suffix makes it a patch container, which is what wins the
    /// chunk lookup, and `pakchunk999` mounts after everything shipped.
    #[arg(long, default_value = "pakchunk999-MJOLNIR-texture_P")]
    pub name: String,
    /// Also write the rewritten payload back out as a PNG — the top mip
    /// exactly as the game will decode it.
    #[arg(long)]
    pub preview: Option<PathBuf>,
    /// More swaps for the same container, as `ASSET=IMAGE` — the same
    /// substring rule for the asset, and `flat-normal` in place of an image
    /// writes a flat (128,128) normal map, for quieting a host's bump map.
    #[arg(long = "pair", value_name = "ASSET=IMAGE")]
    pub pairs: Vec<String>,
}

/// One cooked texture located in the containers.
struct Located {
    container: usize,
    uasset: ChunkEntry,
    ubulk: Option<ChunkEntry>,
    path: String,
}

/// Every asset that looks like a cooked texture, as `(uasset, ubulk)` pairs.
fn all_textures(containers: &[Container]) -> Vec<Located> {
    use std::collections::BTreeMap;
    let mut by_stem: BTreeMap<String, Located> = BTreeMap::new();
    for (ci, c) in containers.iter().enumerate() {
        for (rel, chunk_index) in &c.files {
            let full = c.full_path(rel);
            let (stem, is_uasset) = match () {
                _ if full.ends_with(".uasset") => (full.trim_end_matches(".uasset"), true),
                _ if full.ends_with(".ubulk") => (full.trim_end_matches(".ubulk"), false),
                _ => continue,
            };
            let chunk = c.chunks[*chunk_index];
            let slot = by_stem.entry(stem.to_string()).or_insert_with(|| Located {
                container: ci,
                uasset: chunk,
                ubulk: None,
                path: stem.to_string(),
            });
            if is_uasset {
                slot.container = ci;
                slot.uasset = chunk;
            } else {
                slot.ubulk = Some(chunk);
            }
        }
    }
    by_stem.into_values().collect()
}

/// Resolve `--asset` to exactly one texture.
///
/// An ambiguous substring is an error rather than a silent first-match: a swap
/// writes over whichever asset it picked, and picking the wrong one is a
/// confusing failure to debug in game.
fn locate(containers: &[Container], want: &str) -> Result<Located> {
    let needle = want.to_ascii_lowercase();
    let mut hits: Vec<Located> = all_textures(containers)
        .into_iter()
        .filter(|t| t.path.to_ascii_lowercase().contains(&needle))
        .collect();
    match hits.len() {
        0 => anyhow::bail!("no asset matching {want:?}"),
        1 => Ok(hits.remove(0)),
        n => {
            let names: Vec<&str> = hits.iter().take(8).map(|h| h.path.as_str()).collect();
            anyhow::bail!(
                "{n} assets match {want:?}; narrow it down:\n  {}{}",
                names.join("\n  "),
                if n > 8 { "\n  ..." } else { "" }
            )
        }
    }
}

/// Read a located texture's export blob, bulk payload and parsed header.
fn read(
    containers: &[Container],
    t: &Located,
    oodle: &[PathBuf],
) -> Result<(Vec<u8>, usize, Vec<u8>, ue_texture::Texture)> {
    let c = &containers[t.container];
    let uasset = ue_iostore::read_chunk(c, &t.uasset, None, oodle)?;
    let header = ue_texture::zen_header_size(&uasset).context("not a zen package")?;
    let tex = ue_texture::parse_texture(&uasset[header..]).map_err(|e| anyhow::anyhow!(e))?;
    let ubulk = match &t.ubulk {
        Some(chunk) => ue_iostore::read_chunk(c, chunk, None, oodle)?,
        None => Vec::new(),
    };
    Ok((uasset, header, ubulk, tex))
}

pub fn run(a: TextureArgs) -> Result<()> {
    match a.command {
        TextureCommand::List(a) => list(a),
        TextureCommand::Info(a) => info(a),
        TextureCommand::Export(a) => export(a),
        TextureCommand::Swap(a) => swap(a),
    }
}

fn list(a: ListArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let needle = a.filter.unwrap_or_default().to_ascii_lowercase();

    let mut shown = 0;
    for t in all_textures(&containers) {
        if !t.path.to_ascii_lowercase().contains(&needle) {
            continue;
        }
        if !a.detail {
            println!("{:>12}  {}", t.ubulk.map(|c| c.length).unwrap_or(0), t.path);
            shown += 1;
            continue;
        }
        // Anything that is not really a texture fails to parse; say so on the
        // line rather than dropping it, so a filter never looks like it missed.
        match read(&containers, &t, &oodle) {
            Ok((_, _, _, tex)) => {
                let kind = match tex.payload {
                    ue_texture::Payload::Virtual(_) => "virtual",
                    ue_texture::Payload::Classic(_) => "classic",
                };
                println!(
                    "{:>6}x{:<6} {:<16} {:<8} {:>2} mips  {}",
                    tex.width, tex.height, tex.format, kind, tex.num_mips, t.path
                );
            }
            Err(e) => println!("{:>27}  {:<8} {}  ({e})", "-", "-", t.path),
        }
        shown += 1;
    }
    println!("\n{shown} asset(s)");
    Ok(())
}

fn info(a: OneArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let t = locate(&containers, &a.asset)?;
    let (uasset, header, ubulk, tex) = read(&containers, &t, &oodle)?;

    println!("{}", t.path);
    println!(
        "  container {}",
        containers[t.container]
            .utoc_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    );
    println!("  uasset    {} bytes (zen header {header})", uasset.len());
    println!("  ubulk     {} bytes", ubulk.len());
    println!("  format    {}", tex.format);
    println!("  size      {}x{}", tex.width, tex.height);
    println!("  mips      {}", tex.num_mips);

    match &tex.payload {
        ue_texture::Payload::Virtual(vt) => {
            println!("  payload   virtual texture");
            println!(
                "    tiles   {}px + {}px border = {} bytes each",
                vt.tile_size, vt.tile_border, vt.tile_bytes
            );
            println!("    chunks  {:?}", vt.chunk_sizes);
            let total: u64 = vt.chunk_sizes.iter().map(|s| *s as u64).sum();
            println!(
                "            {total} bytes total, ubulk is {} — {}",
                ubulk.len(),
                if total == ubulk.len() as u64 {
                    "exact"
                } else {
                    "MISMATCH"
                }
            );
            for (m, table) in vt.tables.iter().enumerate() {
                let tiles: usize = (0..table.height)
                    .flat_map(|ty| (0..table.width).map(move |tx| (tx, ty)))
                    .filter(|(tx, ty)| table.has_tile(*tx, *ty))
                    .count();
                println!(
                    "    mip {m:<2} {:>5}x{:<5} grid {}x{}, {tiles} tile(s), chunk {} at +{}",
                    (vt.width >> m).max(1),
                    (vt.height >> m).max(1),
                    table.width,
                    table.height,
                    vt.chunk_index_per_mip[m],
                    vt.mip_offset_in_chunk[m]
                );
            }
        }
        ue_texture::Payload::Classic(mips) => {
            println!("  payload   classic mip chain");
            for (m, mip) in mips.iter().enumerate() {
                let where_ = match &mip.source {
                    ue_texture::MipSource::Bulk { offset, len } => {
                        format!("ubulk +{offset}, {len} bytes")
                    }
                    ue_texture::MipSource::Inline { at, bytes } => {
                        format!("inline at +{at}, {} bytes", bytes.len())
                    }
                };
                println!("    mip {m:<2} {:>5}x{:<5} {where_}", mip.width, mip.height);
            }
        }
    }
    Ok(())
}

/// One texture encoded for writing, and a line saying what it holds.
fn encode(
    tex: &ue_texture::Texture,
    ubulk: &[u8],
    format: Format,
    mip: u32,
) -> Result<(Vec<u8>, String)> {
    if format == Format::Dds {
        let dds = ue_texture::dds::write_dds(tex, ubulk).map_err(|e| anyhow::anyhow!(e))?;
        let what = format!(
            "{}x{} {} x{} mip(s), cooked bytes as shipped",
            tex.width, tex.height, tex.format, tex.num_mips
        );
        return Ok((dds, what));
    }
    let img = ue_texture::assemble_mip(tex, ubulk, mip).map_err(|e| anyhow::anyhow!(e))?;
    let bytes = match format {
        Format::Tif => ue_texture::to_tiff(&img),
        _ => ue_texture::to_png(&img),
    }
    .map_err(|e| anyhow::anyhow!(e))?;
    let what = format!("mip {} {}x{} {}", img.mip, img.width, img.height, img.format);
    Ok((bytes, what))
}

fn export(a: ExportArgs) -> Result<()> {
    if let Some(dir) = &a.out_dir {
        return export_many(&a, dir);
    }
    let (Some(asset), Some(out)) = (&a.asset, &a.out) else {
        anyhow::bail!("give --asset with --out, or --out-dir");
    };
    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let t = locate(&containers, asset)?;
    let (_, _, ubulk, tex) = read(&containers, &t, &oodle)?;
    let (bytes, what) = encode(&tex, &ubulk, Format::of(out), a.mip)?;
    std::fs::write(out, &bytes).with_context(|| format!("cannot write {}", out.display()))?;
    println!("{}\n  {what} -> {} ({} bytes)", t.path, out.display(), bytes.len());
    Ok(())
}

/// The header size a zen package declares, which may be past the bytes given.
fn header_size(head: &[u8]) -> Option<usize> {
    let field = head.get(4..8)?;
    Some(u32::from_le_bytes(field.try_into().unwrap()) as usize)
}

/// Whether a package holds a `Texture2D`, read from its header alone.
///
/// The containers hold far more meshes, materials and level cells than
/// textures, and names do not tell them apart reliably, so the export map does.
fn is_texture(containers: &[Container], t: &Located, oodle: &[PathBuf], class: u64) -> Result<bool> {
    /// Covers nearly every header in one compression block.
    const FIRST_READ: usize = 0x10000;
    let c = &containers[t.container];
    let mut head = ue_iostore::read_chunk(c, &t.uasset, Some(FIRST_READ), oodle)?;
    let size = header_size(&head).context("not a zen package")?;
    if size > head.len() {
        head = ue_iostore::read_chunk(c, &t.uasset, Some(size), oodle)?;
    }
    let package = ue_asset::zen::Package::parse(&head)?;
    Ok(package.exports.iter().any(|e| e.class.0 == class))
}

/// Where an asset goes under the output directory: the container path without
/// its leading `../../../`. Only plain names are kept, so a path out of a
/// container can never land outside the directory.
fn relative_output(asset: &str, format: Format) -> PathBuf {
    let mut out: PathBuf = asset
        .split(['/', '\\'])
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .map(|part| part.replace(':', "_"))
        .collect();
    // Appended, not `set_extension`: an asset name may hold a dot of its own.
    out.as_mut_os_string().push(format!(".{}", format.extension()));
    out
}

/// Run `work` over `items` on a few threads, stopping early on the first error.
fn for_each_parallel<'a, T: Sync>(
    items: &'a [T],
    threads: usize,
    work: impl Fn(&'a T) -> Result<()> + Sync,
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let failed: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..threads.clamp(1, items.len().max(1)) {
            s.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = work(item) {
                        next.store(items.len(), Ordering::Relaxed);
                        failed.lock().unwrap().get_or_insert(e);
                        return;
                    }
                }
            });
        }
    });
    match failed.into_inner().unwrap() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Export every matching texture. One that cannot be decoded is reported and
/// passed over; a file that cannot be written stops the run, since a full disk
/// would fail every texture after it too.
fn export_many(a: &ExportArgs, dir: &Path) -> Result<()> {
    /// `EIoChunkType::ExportBundleData`, a package. A level cell lists its bulk
    /// data beside a `.umap`, so its entry here has no package to read.
    const PACKAGE_CHUNK: u8 = 1;

    let containers = ue_iostore::load_all(&a.src.paks)?;
    let oodle = a.src.oodle_roots();
    let needle = a.filter.as_deref().unwrap_or_default().to_ascii_lowercase();
    let class = ue_asset::package::script_import_index("/Script/Engine.Texture2D");
    // An absolute path lets Windows take asset paths past 260 characters.
    let dir = std::path::absolute(dir)?;

    let assets: Vec<Located> = all_textures(&containers)
        .into_iter()
        .filter(|t| t.uasset.chunk_type == PACKAGE_CHUNK)
        .filter(|t| t.path.to_ascii_lowercase().contains(&needle))
        .collect();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());

    let skipped: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let skip = |t: &Located, e: anyhow::Error| {
        skipped.lock().unwrap().push(format!("{}  ({e})", t.path));
    };
    let found: Mutex<Vec<&Located>> = Mutex::new(Vec::new());
    for_each_parallel(&assets, cores, |t| {
        match is_texture(&containers, t, &oodle, class) {
            Ok(true) => found.lock().unwrap().push(t),
            Ok(false) => {}
            Err(e) => skip(t, e),
        }
        Ok(())
    })?;
    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    if found.is_empty() {
        anyhow::bail!("no texture matching {needle:?}");
    }
    println!("{} texture(s) -> {}", found.len(), dir.display());

    let written = AtomicUsize::new(0);
    let total = AtomicU64::new(0);
    // A decoded 8K texture takes half a gigabyte, so memory sets the limit here.
    for_each_parallel(&found, (cores / 2).min(8), |t| {
        let encoded = read(&containers, t, &oodle)
            .and_then(|(_, _, ubulk, tex)| encode(&tex, &ubulk, a.format, a.mip));
        let (bytes, what) = match encoded {
            Ok(done) => done,
            Err(e) => {
                skip(t, e);
                return Ok(());
            }
        };
        let rel = relative_output(&t.path, a.format);
        let out = dir.join(&rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        std::fs::write(&out, &bytes).with_context(|| format!("cannot write {}", out.display()))?;
        total.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        let n = written.fetch_add(1, Ordering::Relaxed) + 1;
        println!("[{n}/{}] {}  {what}", found.len(), rel.display());
        Ok(())
    })?;

    let mut skipped = skipped.into_inner().unwrap();
    skipped.sort();
    if !skipped.is_empty() {
        println!("\nskipped {}:", skipped.len());
        for line in &skipped {
            println!("  {line}");
        }
    }
    let written = written.into_inner();
    println!(
        "\n{written} texture(s) written, {} skipped, {:.1} MB",
        skipped.len(),
        total.into_inner() as f64 / 1e6
    );
    if written == 0 {
        anyhow::bail!("none of the matching textures could be exported");
    }
    Ok(())
}

/// The replacement image for one swap: a PNG path, or the `flat-normal`
/// keyword for a (128,128) normal map that leaves a surface unperturbed.
fn swap_image(spec: &str) -> Result<Image> {
    if spec == "flat-normal" {
        let px = [128u8, 128, 255, 255];
        return Image::new(4, 4, px.repeat(16)).map_err(|e| anyhow::anyhow!(e));
    }
    let png = std::fs::read(spec).with_context(|| format!("cannot read {spec}"))?;
    Image::from_png(&png).map_err(|e| anyhow::anyhow!(e))
}

/// Rewrite one texture and return the chunk edits it needs: the bulk chunk,
/// and the `.uasset` too when tail mips live inline in the export.
fn swap_one(
    containers: &[Container],
    oodle: &[PathBuf],
    asset: &str,
    img: &Image,
    preview: Option<&PathBuf>,
) -> Result<(usize, Vec<blam_pack::ChunkEdit>)> {
    let t = locate(containers, asset)?;
    let (uasset, header, ubulk, tex) = read(containers, &t, oodle)?;

    println!("{}", t.path);
    println!("  shipped  {}x{} {}", tex.width, tex.height, tex.format);
    println!(
        "  image    {}x{} {}",
        img.width,
        img.height,
        if (img.width, img.height) == (tex.width, tex.height) {
            "(exact)"
        } else {
            "(will be resampled)"
        }
    );

    // Every safety gate — the length invariant and the readback comparison —
    // lives in the crate, so this command and the tag editor cannot drift
    // apart on what counts as a swap worth shipping. The export body goes in
    // too: a classic chain keeps its small mips inline, and without them the
    // texture would revert to the shipped picture in the distance.
    let out = ue_texture::encode::swap_with_export(&tex, &uasset[header..], &ubulk, img)
        .map_err(|e| anyhow::anyhow!("{}: {e}", t.path))?;
    println!(
        "  rewrote  {} mip(s), {} of {} payload bytes changed",
        out.mips,
        out.changed,
        ubulk.len()
    );
    println!("  readback mean channel error {:.2} / 255", out.error);

    if let Some(path) = preview {
        let png = ue_texture::to_png(&out.decoded).map_err(|e| anyhow::anyhow!(e))?;
        std::fs::write(path, &png).with_context(|| format!("cannot write {}", path.display()))?;
        println!("  preview  {}", path.display());
    }

    // A texture with every mip inline (converted maps' small uncompressed
    // maps) has no bulk chunk: the export alone carries its pixels.
    let mut edits = Vec::new();
    match t.ubulk {
        Some(chunk) => edits.push(blam_pack::ChunkEdit {
            label: format!("{}.ubulk", t.path),
            chunk,
            original_len: ubulk.len(),
            patched: out.ubulk,
        }),
        None if out.export.is_some() => {}
        None => anyhow::bail!("{}: no bulk chunk and no inline mips to replace", t.path),
    }
    if let Some(body) = out.export {
        // Same length as the shipped export, so nothing in the zen header
        // moves: the package is the shipped bytes with new pixels in the tail.
        let mut patched = uasset[..header].to_vec();
        patched.extend_from_slice(&body);
        println!(
            "  rewrote  the export too ({} inline mip bytes)",
            body.len()
        );
        edits.push(blam_pack::ChunkEdit {
            label: format!("{}.uasset", t.path),
            chunk: t.uasset,
            original_len: patched.len(),
            patched,
        });
    }
    Ok((t.container, edits))
}

fn swap(a: SwapArgs) -> Result<()> {
    let containers = ue_iostore::load_all(&a.one.src.paks)?;
    let oodle = a.one.src.oodle_roots();

    let mut jobs: Vec<(String, String)> =
        vec![(a.one.asset.clone(), a.image.to_string_lossy().into_owned())];
    for pair in &a.pairs {
        let (asset, image) = pair
            .split_once('=')
            .with_context(|| format!("--pair {pair:?} is not ASSET=IMAGE"))?;
        jobs.push((asset.to_string(), image.to_string()));
    }

    let mut edits = Vec::new();
    let mut container: Option<usize> = None;
    for (i, (asset, image)) in jobs.iter().enumerate() {
        let img = swap_image(image)?;
        let (ci, more) = swap_one(
            &containers,
            &oodle,
            asset,
            &img,
            if i == 0 { a.preview.as_ref() } else { None },
        )?;
        match container {
            None => container = Some(ci),
            Some(c) if c != ci => anyhow::bail!(
                "{asset} lives in a different shipped container from the first texture; \
                 one override container can only shadow one source"
            ),
            _ => {}
        }
        edits.extend(more);
    }
    let source = &containers[container.expect("at least one swap")];
    let built =
        blam_pack::build_override(source, &oodle, &edits).map_err(|e| anyhow::anyhow!(e))?;

    for p in &built.entries {
        println!(
            "  chunk    id {:#018x} index {} type {} (from {})",
            p.id.id,
            p.id.index,
            p.id.kind,
            source
                .utoc_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        );
    }

    std::fs::create_dir_all(&a.out_dir)?;
    let utoc = a.out_dir.join(format!("{}.utoc", a.name));
    let ucas = a.out_dir.join(format!("{}.ucas", a.name));
    std::fs::write(&utoc, &built.utoc)?;
    std::fs::write(&ucas, &built.ucas)?;
    blam_pack::verify_written(&utoc, &oodle, &built.expect).map_err(|e| anyhow::anyhow!(e))?;

    // A container without a `.pak` sibling is never discovered, so an empty
    // one rides along (`ue_iostore::pak::write_stub`).
    let pak = a.out_dir.join(format!("{}.pak", a.name));
    std::fs::write(&pak, ue_iostore::pak::stub_for(&a.name))?;

    println!("\n  wrote {} ({} bytes)", utoc.display(), built.utoc.len());
    println!("  wrote {} ({} bytes)", ucas.display(), built.ucas.len());
    if pak.exists() {
        println!("  wrote {}", pak.display());
    }
    println!("\n  verified: the container reads back byte-exact through the game's own path.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        command: TextureCommand,
    }

    fn parse(args: &str) -> Result<ExportArgs, clap::Error> {
        let argv = "mjolnir export --paks p".split(' ').chain(args.split_whitespace());
        Cli::try_parse_from(argv).map(|c| match c.command {
            TextureCommand::Export(a) => a,
            _ => unreachable!(),
        })
    }

    #[test]
    fn export_takes_one_texture_or_a_directory_but_not_a_mix() {
        assert!(parse("--asset T_x --out x.png").is_ok());
        let many = parse("--out-dir d --filter rifle --format dds").unwrap();
        assert_eq!(many.format, Format::Dds);
        assert!(parse("--out-dir d").is_ok());

        for bad in [
            "",
            "--asset T_x",
            "--out x.png",
            "--filter rifle",
            "--asset T_x --out x.png --format dds",
            "--asset T_x --out x.png --filter rifle",
            "--asset T_x --out-dir d",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn output_paths_keep_the_game_layout_and_stay_inside() {
        let rel = |asset| relative_output(asset, Format::Png);
        assert_eq!(
            rel("../../../Meteorite/Content/A/T_x"),
            Path::new("Meteorite/Content/A/T_x.png")
        );
        assert_eq!(rel("a/T_v1.5_D"), Path::new("a/T_v1.5_D.png"));
        for hostile in ["/etc/x", "C:/x", "a/../../../x", "..\\..\\x", "\\etc\\x"] {
            let out = rel(hostile);
            assert!(
                out.components().all(|c| matches!(c, std::path::Component::Normal(_))),
                "{hostile} became {}",
                out.display()
            );
        }
    }

    #[test]
    fn a_failure_stops_the_rest_and_is_returned() {
        let items: Vec<usize> = (0..1000).collect();
        let ran = AtomicUsize::new(0);
        let run = |fail_at: usize| {
            for_each_parallel(&items, 1, |&i| {
                ran.fetch_add(1, Ordering::Relaxed);
                anyhow::ensure!(i != fail_at, "item {i}");
                Ok(())
            })
        };
        assert_eq!(run(3).unwrap_err().to_string(), "item 3");
        assert_eq!(ran.swap(0, Ordering::Relaxed), 4);
        run(usize::MAX).unwrap();
        assert_eq!(ran.into_inner(), 1000);
    }
}
