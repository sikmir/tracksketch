//! Map frame: Web Mercator math, the visible extent and the camera.

use std::f64::consts::PI;

/// Logical pixels of the whole world at zoom 0 (MapLibre uses 512px tiles).
pub const WORLD: f64 = 512.0;
const EARTH_CIRCUMFERENCE: f64 = 40_075_016.686;

/// Normalised Web Mercator x in [0, 1].
pub fn mx(lon: f64) -> f64 {
    (lon + 180.0) / 360.0
}

/// Normalised Web Mercator y in [0, 1], 0 at the north edge.
pub fn my(lat: f64) -> f64 {
    let r = lat.to_radians();
    (1.0 - (r.tan() + 1.0 / r.cos()).ln() / PI) / 2.0
}

pub fn lon(x: f64) -> f64 {
    x * 360.0 - 180.0
}

pub fn lat(y: f64) -> f64 {
    (PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees()
}

/// The visible map: extent in normalised Mercator and logical pixel size.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    /// Fits `points` (lon, lat) with `pad` (fraction of the extent) on each
    /// side into a `width` logical pixels wide frame. With no `height`, the
    /// aspect follows the track, kept between 4:5 (portrait) and 16:9.
    pub fn fit(
        points: &[(f64, f64)],
        pad: f64,
        width: u32,
        height: Option<u32>,
        max_zoom: f64,
    ) -> Frame {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(lo, la) in points {
            let (x, y) = (mx(lo), my(la));
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        // Never zoom in past max_zoom: grow a tiny extent around its centre.
        let min_span = width as f64 / (WORLD * 2f64.powf(max_zoom));
        let (mut dx, mut dy) = ((x1 - x0).max(min_span / 4.0), (y1 - y0).max(min_span / 4.0));
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        dx *= 1.0 + 2.0 * pad;
        dy *= 1.0 + 2.0 * pad;
        let height = height.unwrap_or_else(|| {
            let aspect = (dx / dy).clamp(0.8, 16.0 / 9.0);
            (width as f64 / aspect).round() as u32
        });
        let aspect = width as f64 / height as f64;
        if dx / dy > aspect {
            dy = dx / aspect;
        } else {
            dx = dy * aspect;
        }
        if dx < min_span {
            dx = min_span;
            dy = dx / aspect;
        }
        Frame {
            x0: cx - dx / 2.0,
            y0: cy - dy / 2.0,
            x1: cx + dx / 2.0,
            y1: cy + dy / 2.0,
            width,
            height,
        }
    }

    pub fn zoom(&self) -> f64 {
        (self.width as f64 / ((self.x1 - self.x0) * WORLD)).log2()
    }

    pub fn center(&self) -> (f64, f64) {
        (
            lon((self.x0 + self.x1) / 2.0),
            lat((self.y0 + self.y1) / 2.0),
        )
    }

    /// Ground metres per logical pixel at the frame centre.
    pub fn metres_per_px(&self) -> f64 {
        let (_, la) = self.center();
        EARTH_CIRCUMFERENCE * la.to_radians().cos() / (WORLD * 2f64.powf(self.zoom()))
    }

    /// Logical pixel (from the top-left corner) to (lon, lat).
    pub fn unproject(&self, px: f64, py: f64) -> (f64, f64) {
        let x = self.x0 + px / self.width as f64 * (self.x1 - self.x0);
        let y = self.y0 + py / self.height as f64 * (self.y1 - self.y0);
        (lon(x), lat(y))
    }

    /// The frame grown by `f` of its size on each side, in normalised Mercator.
    pub fn grown(&self, f: f64) -> (f64, f64, f64, f64) {
        let (dx, dy) = ((self.x1 - self.x0) * f, (self.y1 - self.y0) * f);
        (self.x0 - dx, self.y0 - dy, self.x1 + dx, self.y1 + dy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_roundtrip() {
        for &(lo, la) in &[(44.2, 40.5), (-73.9, 40.7), (31.0, 61.0), (0.0, 0.0)] {
            assert!((lon(mx(lo)) - lo).abs() < 1e-9);
            assert!((lat(my(la)) - la).abs() < 1e-9);
        }
    }

    #[test]
    fn fit_keeps_aspect_and_points() {
        let pts = [(44.1, 40.4), (44.3, 40.6)];
        let f = Frame::fit(&pts, 0.1, 1200, Some(800), 16.0);
        let r = (f.x1 - f.x0) / (f.y1 - f.y0);
        assert!((r - 1.5).abs() < 1e-9);
        for &(lo, la) in &pts {
            assert!(mx(lo) > f.x0 && mx(lo) < f.x1 && my(la) > f.y0 && my(la) < f.y1);
        }
    }

    #[test]
    fn fit_caps_zoom() {
        let f = Frame::fit(&[(44.2, 40.5), (44.2001, 40.5001)], 0.1, 1000, None, 14.0);
        assert!(f.zoom() <= 14.0 + 1e-9);
    }
}
