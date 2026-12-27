//! Contour lines from a DEM grid, as GeoJSON for the style.

use crate::dem::Grid;
use crate::frame::{self, Frame};
use anyhow::Result;
use geo::{Euclidean, Length, LineString, Simplify};
use serde_json::{Value, json};

/// Contour intervals to choose from, in metres.
const INTERVALS: [f64; 10] = [
    5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 250.0, 500.0, 1000.0,
];

pub struct Contours {
    pub interval: f64,
    pub index: f64,
    pub geojson: Value,
}

/// Every 5th line is an index contour, except for intervals that do not
/// divide evenly into round numbers.
pub fn index_for(interval: f64) -> f64 {
    match interval as u32 {
        25 => 100.0,
        250 => 1000.0,
        _ => interval * 5.0,
    }
}

/// Picks the smallest interval that keeps contours at least `min_px` logical
/// pixels apart on most (90%) of the frame's slopes.
pub fn auto_interval(grid: &Grid, frame: &Frame, min_px: f64) -> f64 {
    let (_, la) = frame.center();
    let cell_m = grid.step * 40_075_016.686 * la.to_radians().cos();
    let mut slopes = Vec::new();
    for r in 1..grid.h - 1 {
        let y = grid.y0 + r as f64 * grid.step;
        if y < frame.y0 || y > frame.y1 {
            continue;
        }
        for c in 1..grid.w - 1 {
            let x = grid.x0 + c as f64 * grid.step;
            if x < frame.x0 || x > frame.x1 {
                continue;
            }
            let i = r * grid.w + c;
            let gx = (grid.z[i + 1] - grid.z[i - 1]) / (2.0 * cell_m);
            let gy = (grid.z[i + grid.w] - grid.z[i - grid.w]) / (2.0 * cell_m);
            slopes.push(gx.hypot(gy));
        }
    }
    if slopes.is_empty() {
        return 100.0;
    }
    let k = slopes.len() * 9 / 10;
    let slope = *slopes.select_nth_unstable_by(k, f64::total_cmp).1;
    let need = min_px * frame.metres_per_px() * slope;
    INTERVALS
        .iter()
        .copied()
        .find(|&i| i >= need)
        .unwrap_or(1000.0)
}

/// Gaussian blur in place; contours of raw 30 m data are jagged.
fn blur(grid: &mut Grid, sigma: f64) {
    if sigma <= 0.0 {
        return;
    }
    let r = (sigma * 3.0).ceil() as isize;
    let k: Vec<f64> = (-r..=r)
        .map(|i| (-(i * i) as f64 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f64 = k.iter().sum();
    let k: Vec<f64> = k.iter().map(|v| v / sum).collect();
    let (w, h) = (grid.w as isize, grid.h as isize);
    let mut tmp = vec![0.0; grid.z.len()];
    for y in 0..h {
        for x in 0..w {
            tmp[(y * w + x) as usize] = (-r..=r)
                .map(|i| grid.z[(y * w + (x + i).clamp(0, w - 1)) as usize] * k[(i + r) as usize])
                .sum();
        }
    }
    for y in 0..h {
        for x in 0..w {
            grid.z[(y * w + x) as usize] = (-r..=r)
                .map(|i| tmp[((y + i).clamp(0, h - 1) * w + x) as usize] * k[(i + r) as usize])
                .sum();
        }
    }
}

pub fn build(
    mut grid: Grid,
    frame: &Frame,
    interval: Option<f64>,
    min_px: f64,
) -> Result<Contours> {
    // Blur by about 1.5 logical pixels, whatever the DEM resolution.
    let px = (frame.x1 - frame.x0) / frame.width as f64;
    let sigma = 1.5 * px / grid.step;
    blur(&mut grid, sigma);
    let interval = interval.unwrap_or_else(|| auto_interval(&grid, frame, min_px));
    let index = index_for(interval);

    let (lo, hi) = grid
        .z
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let mut thresholds = Vec::new();
    let mut t = (lo / interval).ceil() * interval;
    while t <= hi {
        thresholds.push(t);
        t += interval;
    }
    let lines = contour::ContourBuilder::new(grid.w, grid.h, true)
        .x_origin(grid.x0)
        .y_origin(grid.y0)
        .x_step(grid.step)
        .y_step(grid.step)
        .lines(&grid.z, &thresholds)?;

    let eps = 0.3 * px;
    let min_len = 12.0 * px;
    let mut features = Vec::new();
    for line in lines {
        let (mls, ele) = line.into_inner();
        for ls in mls {
            let ls: LineString<f64> = ls.simplify(eps);
            if Euclidean.length(&ls) < min_len {
                continue;
            }
            let coords: Vec<[f64; 2]> = ls
                .coords()
                .map(|c| [frame::lon(c.x), frame::lat(c.y)])
                .collect();
            features.push(json!({
                "type": "Feature",
                "properties": { "ele": ele, "index": (ele / index).round() * index == ele },
                "geometry": { "type": "LineString", "coordinates": coords },
            }));
        }
    }
    Ok(Contours {
        interval,
        index,
        geojson: json!({ "type": "FeatureCollection", "features": features }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_contours() {
        assert_eq!(index_for(10.0), 50.0);
        assert_eq!(index_for(20.0), 100.0);
        assert_eq!(index_for(25.0), 100.0);
        assert_eq!(index_for(250.0), 1000.0);
    }
}
