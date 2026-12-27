//! Label lines for rivers: the general course of each named river.
//!
//! MapLibre sets a line label only where the line bends little along the
//! word; a meandering tributary at 1:300 000 never does. Cartographers letter
//! such rivers along their trend instead, and so do we: the river's OSM ways
//! are joined into chains, which are simplified and smoothed until only the
//! trend is left. The style draws the river from the tiles and the name along
//! this line, off to one side.

use crate::frame::{self, Frame};
use geo::{ChaikinSmoothing, Euclidean, Length, LineString, Simplify};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

type Pt = (f64, f64);

/// A river: its name tags and the point lists of its ways.
type River = (Map<String, Value>, Vec<Vec<Pt>>);

/// A way from an Overpass `out geom` answer: its name tags and points.
struct Way {
    tags: Map<String, Value>,
    pts: Vec<Pt>,
}

fn key(p: Pt) -> (i64, i64) {
    ((p.0 * 1e7).round() as i64, (p.1 * 1e7).round() as i64)
}

/// Joins ways that share end points into the longest chains it can, greedily.
/// Ways of one river share nodes at their ends; braids and side channels
/// just start chains of their own.
fn chains(mut ways: Vec<Vec<Pt>>) -> Vec<Vec<Pt>> {
    let mut ends: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        ends.entry(key(w[0])).or_default().push(i);
        ends.entry(key(*w.last().unwrap())).or_default().push(i);
    }
    let mut used = vec![false; ways.len()];
    let mut out = Vec::new();
    for start in 0..ways.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut chain = std::mem::take(&mut ways[start]);
        // Grow forwards, then reverse and grow the other end the same way.
        for _ in 0..2 {
            loop {
                let end = key(*chain.last().unwrap());
                let next = ends
                    .get(&end)
                    .and_then(|c| c.iter().copied().find(|&j| !used[j]));
                let Some(j) = next else { break };
                used[j] = true;
                let mut w = std::mem::take(&mut ways[j]);
                if key(w[0]) != end {
                    w.reverse();
                }
                chain.extend(w.into_iter().skip(1));
            }
            chain.reverse();
        }
        out.push(chain);
    }
    out
}

/// Named waterways from an Overpass answer (which may hold other ways too).
fn ways(answer: &Value) -> Vec<Way> {
    answer["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let pts: Vec<Pt> = e["geometry"]
                .as_array()?
                .iter()
                .filter_map(|p| Some((p["lon"].as_f64()?, p["lat"].as_f64()?)))
                .collect();
            let tags: Map<String, Value> = e["tags"]
                .as_object()?
                .iter()
                .filter(|(k, _)| k.starts_with("name") || *k == "waterway")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            (pts.len() >= 2 && tags.contains_key("name") && tags.contains_key("waterway"))
                .then_some(Way { tags, pts })
        })
        .collect()
}

/// Distance from the map edge, in logical pixels, that labels keep.
const MARGIN: f64 = 24.0;

/// The runs of `line` inside the `w`×`h` rectangle shrunk by `m`. Smoothed
/// lines have short segments, so cutting at vertices is close enough.
fn inside(line: &LineString<f64>, w: f64, h: f64, m: f64) -> Vec<LineString<f64>> {
    let mut runs = Vec::new();
    let mut run = Vec::new();
    for c in line.coords() {
        if c.x >= m && c.x <= w - m && c.y >= m && c.y <= h - m {
            run.push(*c);
        } else if !run.is_empty() {
            runs.push(LineString::new(std::mem::take(&mut run)));
        }
    }
    if run.len() >= 2 {
        runs.push(LineString::new(run));
    }
    runs.retain(|r| r.0.len() >= 2);
    runs
}

/// Smoothed label lines for the named waterways in `answer`, as GeoJSON
/// with the OSM name tags as properties (so the style's name expression
/// works on them) and `class` for the waterway type.
pub fn river_lines(answer: &Value, frame: &Frame) -> Value {
    let (sx, sy) = (
        frame.width as f64 / (frame.x1 - frame.x0),
        frame.height as f64 / (frame.y1 - frame.y0),
    );
    // Work in logical pixels, so tolerances are distances on the map.
    let to_px = |p: Pt| {
        (
            (frame::mx(p.0) - frame.x0) * sx,
            (frame::my(p.1) - frame.y0) * sy,
        )
    };
    let to_ll = |x: f64, y: f64| {
        let (lo, la) = (frame::lon(frame.x0 + x / sx), frame::lat(frame.y0 + y / sy));
        [lo, la]
    };

    let mut by_name: HashMap<String, River> = HashMap::new();
    for w in ways(answer) {
        let name = w.tags["name"].as_str().unwrap_or_default().to_string();
        let e = by_name
            .entry(name)
            .or_insert_with(|| (w.tags.clone(), Vec::new()));
        e.1.push(w.pts);
    }

    let mut features = Vec::new();
    for (tags, ws) in by_name.into_values() {
        for chain in chains(ws) {
            let line: LineString<f64> = chain.into_iter().map(to_px).collect::<Vec<_>>().into();
            // Keep the trend, lose the meanders, then round the corners.
            let trend = line.simplify(16.0).chaikin_smoothing(4);
            // Labels must not run off the map: keep the parts well inside.
            for part in inside(&trend, frame.width as f64, frame.height as f64, MARGIN) {
                if Euclidean.length(&part) < 80.0 {
                    continue;
                }
                let coords: Vec<[f64; 2]> = part.coords().map(|c| to_ll(c.x, c.y)).collect();
                let mut props = tags.clone();
                if let Some(w) = props.remove("waterway") {
                    props.insert("class".into(), w);
                }
                features.push(json!({
                    "type": "Feature",
                    "properties": props,
                    "geometry": { "type": "LineString", "coordinates": coords },
                }));
            }
        }
    }
    json!({ "type": "FeatureCollection", "features": features })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chains_join_reversed_ways() {
        let a = vec![(0.0, 0.0), (1.0, 0.0)];
        let b = vec![(2.0, 0.0), (1.0, 0.0)]; // reversed, shares (1,0)
        let c = vec![(2.0, 0.0), (3.0, 0.0)];
        let d = vec![(9.0, 9.0), (9.0, 8.0)]; // apart
        let mut out = chains(vec![b, d, a, c]);
        out.sort_by_key(|c| std::cmp::Reverse(c.len()));
        assert_eq!(out.len(), 2);
        let xs: Vec<f64> = out[0].iter().map(|p| p.0).collect();
        assert!(
            xs == [0.0, 1.0, 2.0, 3.0] || xs == [3.0, 2.0, 1.0, 0.0],
            "{xs:?}"
        );
    }

    #[test]
    fn inside_splits_at_the_margin() {
        let l: LineString<f64> = vec![
            (5.0, 50.0),
            (30.0, 50.0),
            (60.0, 50.0),
            (95.0, 50.0),
            (60.0, 60.0),
            (40.0, 60.0),
        ]
        .into();
        let runs = inside(&l, 100.0, 100.0, 10.0);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].0.len(), 2);
        assert_eq!(runs[1].0.len(), 2);
    }

    #[test]
    fn unnamed_ways_are_skipped() {
        let a = json!({ "elements": [
            { "tags": { "railway": "rail", "name": "Ветка" }, "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] },
            { "tags": { "waterway": "river" }, "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] },
            { "tags": { "waterway": "river", "name": "Саба", "name:en": "Saba", "wikidata": "Q1" },
              "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] },
        ]});
        let w = ways(&a);
        assert_eq!(w.len(), 1);
        assert!(w[0].tags.contains_key("name:en") && !w[0].tags.contains_key("wikidata"));
    }
}
