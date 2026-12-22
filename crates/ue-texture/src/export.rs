//! Writing textures out as files, one or many. The command line and the tag
//! editor share this, so both name and encode a file the same way.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// One mip, decoded to RGBA.
    Png,
    /// One mip, decoded to RGBA.
    Tif,
    /// Every mip in the cooked pixel format, nothing re-encoded.
    Dds,
}

impl Format {
    /// The format an extension names, without its dot.
    pub fn from_extension(ext: &str) -> Option<Format> {
        match ext.to_ascii_lowercase().as_str() {
            "png" => Some(Format::Png),
            "tif" | "tiff" => Some(Format::Tif),
            "dds" => Some(Format::Dds),
            _ => None,
        }
    }

    /// The format a file name asks for; anything unrecognised is a PNG.
    pub fn of(path: &Path) -> Format {
        path.extension()
            .and_then(|e| e.to_str())
            .and_then(Format::from_extension)
            .unwrap_or(Format::Png)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Tif => "tif",
            Format::Dds => "dds",
        }
    }
}

/// One texture encoded for writing, and a line saying what it holds. `mip`
/// picks the mip for PNG and TIFF; a DDS always carries every one.
pub fn encode(
    tex: &Texture,
    ubulk: &[u8],
    format: Format,
    mip: u32,
) -> Result<(Vec<u8>, String), String> {
    if format == Format::Dds {
        let what = format!(
            "{}x{} {} x{} mip(s), cooked bytes as shipped",
            tex.width, tex.height, tex.format, tex.num_mips
        );
        return Ok((crate::dds::write_dds(tex, ubulk)?, what));
    }
    let img = crate::assemble_mip(tex, ubulk, mip)?;
    let bytes = match format {
        Format::Tif => crate::to_tiff(&img)?,
        _ => crate::to_png(&img)?,
    };
    let what = format!("mip {} {}x{} {}", img.mip, img.width, img.height, img.format);
    Ok((bytes, what))
}

/// Where an asset goes under an output directory: its path without any leading
/// `../../../`. Only plain names are kept, so a path out of a container can
/// never land outside the directory.
pub fn relative_output(asset: &str, format: Format) -> PathBuf {
    let mut out: PathBuf = asset
        .split(['/', '\\'])
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .map(|part| part.replace(':', "_"))
        .collect();
    // Appended, not `set_extension`: an asset name may hold a dot of its own.
    out.as_mut_os_string().push(format!(".{}", format.extension()));
    out
}

/// Threads for a run that decodes whole textures. A decoded 8K texture takes
/// half a gigabyte, so memory sets the limit rather than the core count.
pub fn decode_threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    (cores / 2).clamp(1, 8)
}

/// Run `work` over `items` on a few threads, stopping early on the first error.
pub fn for_each_parallel<'a, T: Sync, E: Send>(
    items: &'a [T],
    threads: usize,
    work: impl Fn(&'a T) -> Result<(), E> + Sync,
) -> Result<(), E> {
    let next = AtomicUsize::new(0);
    let failed: Mutex<Option<E>> = Mutex::new(None);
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

#[cfg(test)]
mod tests {
    use super::*;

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
                if i == fail_at { Err(i) } else { Ok(()) }
            })
        };
        assert_eq!(run(3), Err(3));
        assert_eq!(ran.swap(0, Ordering::Relaxed), 4);
        assert_eq!(run(usize::MAX), Ok(()));
        assert_eq!(ran.into_inner(), 1000);
    }
}
