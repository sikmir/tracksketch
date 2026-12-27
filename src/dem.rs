//! Elevation from Terrarium-encoded tiles: fetched for the frame only,
//! cached under $XDG_CACHE_HOME/tracksketch, mosaicked into one grid.

use crate::frame::Frame;
use anyhow::{Context, Result, bail};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Source {
    /// Mapterhorn: Copernicus GLO-30 worldwide plus national DEMs, 512px WebP.
    Mapterhorn,
    /// AWS Terrain Tiles (Mapzen), SRTM-based, 256px PNG.
    Aws,
}

impl Source {
    fn url(self, z: u32, x: u32, y: u32) -> String {
        match self {
            Source::Mapterhorn => format!("https://tiles.mapterhorn.com/{z}/{x}/{y}.webp"),
            Source::Aws => {
                format!("https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png")
            }
        }
    }
    fn tile_size(self) -> u32 {
        match self {
            Source::Mapterhorn => 512,
            Source::Aws => 256,
        }
    }
    fn max_zoom(self) -> u32 {
        match self {
            Source::Mapterhorn => 12,
            Source::Aws => 15,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Source::Mapterhorn => "mapterhorn",
            Source::Aws => "aws-terrarium",
        }
    }
    pub fn attribution(self) -> &'static str {
        match self {
            Source::Mapterhorn => "Mapterhorn",
            Source::Aws => "Mapzen Terrain Tiles",
        }
    }
}

/// Elevations in metres on a regular grid in normalised Web Mercator.
pub struct Grid {
    pub w: usize,
    pub h: usize,
    /// Mercator coordinates of cell (0, 0).
    pub x0: f64,
    pub y0: f64,
    /// Mercator size of one cell.
    pub step: f64,
    pub z: Vec<f64>,
}

const MAX_TILES: u32 = 64;

/// Fetches the tiles covering the frame (plus a margin, so contours run off
/// the edges), at about one grid cell per logical map pixel.
pub fn load(src: Source, frame: &Frame) -> Result<Grid> {
    let (x0, y0, x1, y1) = frame.grown(0.03);
    let per_tile = (src.tile_size() as f64 / 512.0).log2(); // 256px tiles: -1
    let mut z = (frame.zoom() - per_tile)
        .floor()
        .clamp(0.0, src.max_zoom() as f64) as u32;
    let range = |z: u32| {
        let n = (1u32 << z) as f64;
        let t = |v: f64| (v * n).floor().clamp(0.0, n - 1.0) as u32;
        (t(x0), t(y0), t(x1), t(y1))
    };
    let (mut tx0, mut ty0, mut tx1, mut ty1) = range(z);
    while z > 0 && (tx1 - tx0 + 1) * (ty1 - ty0 + 1) > MAX_TILES {
        z -= 1;
        (tx0, ty0, tx1, ty1) = range(z);
    }
    let ts = src.tile_size() as usize;
    let (cols, rows) = ((tx1 - tx0 + 1) as usize, (ty1 - ty0 + 1) as usize);
    let (w, h) = (cols * ts, rows * ts);
    let mut grid = vec![0.0f64; w * h];

    let tiles: Vec<(u32, u32)> = (ty0..=ty1)
        .flat_map(|y| (tx0..=tx1).map(move |x| (x, y)))
        .collect();
    let decoded: Vec<Result<Option<Vec<f64>>>> = std::thread::scope(|s| {
        let handles: Vec<_> = tiles
            .chunks(tiles.len().div_ceil(8))
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|&(x, y)| tile(src, z, x, y))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("DEM fetch thread panicked"))
            .collect()
    });
    for (&(x, y), t) in tiles.iter().zip(decoded) {
        // A missing tile (open sea in some sources) stays at 0 m.
        let Some(t) = t? else { continue };
        let (ox, oy) = ((x - tx0) as usize * ts, (y - ty0) as usize * ts);
        for r in 0..ts {
            grid[(oy + r) * w + ox..(oy + r) * w + ox + ts]
                .copy_from_slice(&t[r * ts..(r + 1) * ts]);
        }
    }
    let n = (1u32 << z) as f64;
    let step = 1.0 / (n * ts as f64);
    // Terrarium samples are pixel centres.
    Ok(Grid {
        w,
        h,
        x0: tx0 as f64 / n + step / 2.0,
        y0: ty0 as f64 / n + step / 2.0,
        step,
        z: grid,
    })
}

fn tile(src: Source, z: u32, x: u32, y: u32) -> Result<Option<Vec<f64>>> {
    let ext = if src == Source::Aws { "png" } else { "webp" };
    let path = crate::http::cache_dir()
        .join(src.name())
        .join(format!("{z}/{x}/{y}.{ext}"));
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(_) => {
            let Some(b) = crate::http::get(&src.url(z, x, y))? else {
                return Ok(None);
            };
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).ok();
                std::fs::write(&path, &b).ok();
            }
            b
        }
    };
    let img = image::load_from_memory(&bytes)
        .with_context(|| format!("decode DEM tile {z}/{x}/{y}"))?
        .to_rgb8();
    let ts = src.tile_size();
    if img.width() != ts || img.height() != ts {
        bail!(
            "DEM tile {z}/{x}/{y} is {}x{}, expected {ts}",
            img.width(),
            img.height()
        );
    }
    Ok(Some(
        img.pixels()
            .map(|p| p[0] as f64 * 256.0 + p[1] as f64 + p[2] as f64 / 256.0 - 32768.0)
            .collect(),
    ))
}
