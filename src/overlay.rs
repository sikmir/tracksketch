//! GeoJSON for what the style draws on top of the base map.

use crate::frame::Frame;
use crate::track::{LonLat, Trip};
use serde_json::{Value, json};

fn point(p: LonLat, props: Value) -> Value {
    json!({ "type": "Feature", "properties": props, "geometry": { "type": "Point", "coordinates": [p.0, p.1] } })
}

fn linestring(pts: &[LonLat], props: Value) -> Value {
    let c: Vec<[f64; 2]> = pts.iter().map(|p| [p.0, p.1]).collect();
    json!({ "type": "Feature", "properties": props, "geometry": { "type": "LineString", "coordinates": c } })
}

/// An axis-aligned rectangle from its top-left and bottom-right corners.
fn rect(a: LonLat, b: LonLat, props: Value) -> Value {
    let ring = [[a.0, a.1], [b.0, a.1], [b.0, b.1], [a.0, b.1], [a.0, a.1]];
    json!({ "type": "Feature", "properties": props, "geometry": { "type": "Polygon", "coordinates": [ring] } })
}

/// Days as lines (`active` unless another day is selected), the start and
/// finish of the active part, and numbered camps.
pub fn track(trip: &Trip, day: Option<usize>) -> Value {
    let mut f = Vec::new();
    for (i, d) in trip.days.iter().enumerate() {
        let props = json!({ "kind": "day", "day": i + 1, "active": day.is_none_or(|n| n == i) });
        f.extend(d.iter().map(|seg| linestring(seg, props.clone())));
    }
    let active: Vec<&Vec<LonLat>> = match day {
        Some(n) => trip.days[n].iter().collect(),
        None => trip.days.iter().flatten().collect(),
    };
    if let (Some(first), Some(last)) = (active.first(), active.last()) {
        f.push(point(first[0], json!({ "kind": "start" })));
        f.push(point(*last.last().unwrap(), json!({ "kind": "finish" })));
    }
    for (i, &c) in trip.camps.iter().enumerate() {
        f.push(point(c, json!({ "kind": "camp", "n": i + 1 })));
    }
    json!({ "type": "FeatureCollection", "features": f })
}

/// A round scale bar length near `target` metres: 1, 2 or 5 times 10^k.
fn nice(target: f64) -> f64 {
    let p = 10f64.powf(target.log10().floor());
    [5.0, 2.0, 1.0]
        .into_iter()
        .map(|m| m * p)
        .find(|&v| v <= target)
        .unwrap_or(p)
}

/// Units in Russian with --lang ru, international otherwise.
fn distance_label(m: f64, lang: Option<&str>) -> String {
    let ru = lang == Some("ru");
    if m >= 1000.0 {
        format!("{} {}", m / 1000.0, if ru { "км" } else { "km" })
    } else {
        format!("{m} {}", if ru { "м" } else { "m" })
    }
}

/// Scale bar (bottom left) and attribution (bottom right).
pub fn furniture(frame: &Frame, lang: Option<&str>, attribution: &str) -> Value {
    let (w, h) = (frame.width as f64, frame.height as f64);
    let mpp = frame.metres_per_px();
    let metres = nice(0.18 * w * mpp);
    let len = metres / mpp;
    let (x, y) = (16.0, h - 16.0);
    let at = |px: f64, py: f64| frame.unproject(px, py);
    let label = distance_label(metres, lang);
    // White backing so contours do not run through the bar.
    let bar_w = len + 14.0 + 7.0 * label.chars().count() as f64;
    let attrib_w = 4.2 * attribution.chars().count() as f64;
    let features = vec![
        rect(at(x - 6.0, y - 12.0), at(x + bar_w, h), json!({})),
        rect(at(w - attrib_w - 8.0, h - 13.0), at(w, h), json!({})),
        linestring(&[at(x, y), at(x + len, y)], json!({})),
        linestring(&[at(x, y - 5.0), at(x, y)], json!({})),
        linestring(&[at(x + len, y - 5.0), at(x + len, y)], json!({})),
        linestring(
            &[at(x + len / 2.0, y - 3.0), at(x + len / 2.0, y)],
            json!({}),
        ),
        point(
            at(x + len + 6.0, y - 1.0),
            json!({ "text": label, "anchor": "left" }),
        ),
        point(
            at(w - 5.0, h - 3.0),
            json!({ "text": attribution, "anchor": "bottom-right", "size": 7.5, "color": "#808080" }),
        ),
    ];
    json!({ "type": "FeatureCollection", "features": features })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_lengths() {
        assert_eq!(nice(1800.0), 1000.0);
        assert_eq!(nice(2600.0), 2000.0);
        assert_eq!(nice(7000.0), 5000.0);
        assert_eq!(nice(450.0), 200.0);
    }

    #[test]
    fn labels() {
        assert_eq!(distance_label(2000.0, Some("ru")), "2 км");
        assert_eq!(distance_label(500.0, None), "500 m");
    }
}
