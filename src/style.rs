//! The map style: a MapLibre style document built for one frame and profile.
//!
//! Base data comes from OpenMapTiles-schema vector tiles; the track, the
//! contours and the map furniture (scale bar, attribution) are inline GeoJSON.

use crate::frame::Frame;
use serde_json::{Value, json};

pub const TILES: &str = "https://tiles.openfreemap.org/planet";
pub const GLYPHS: &str = "https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf";

const REGULAR: &str = "Noto Sans Regular";
const ITALIC: &str = "Noto Sans Italic";
const BOLD: &str = "Noto Sans Bold";

// Palette: four hues on white. Water blue, relief brown, the rest near-black,
// the track red.
const BG: &str = "#ffffff";
const WATER_FILL: &str = "#d4e6f5";
const WATER_EDGE: &str = "#7fb0dd";
const WATER_LINE: &str = "#3d80c8";
const WATER_TEXT: &str = "#2a64a8";
const GLACIER_FILL: &str = "#f0f7fc";
const GLACIER_EDGE: &str = "#8dbde3";
const CONTOUR: &str = "#c8a27a";
const CONTOUR_INDEX: &str = "#b08559";
const ROAD: &str = "#3a3a3a";
const BORDER: &str = "#9a9a9a";
const INK: &str = "#1e1e1e";
const TRACK: &str = "#d7191c";
const TRACK_OTHER: &str = "#b9b9b9";
const HALO: &str = "#ffffff";

/// Railway width and its white dashes, in logical pixels (roads: 0.7–2.2).
const RAIL_W: f64 = 2.8;
const RAIL_DASH_W: f64 = 1.6;
/// Tracks (dashed), between minor (0.7) and tertiary (1.0) roads.
const TRACK_W: f64 = 0.9;
/// Streams: well under rivers (1.6) and canals (1.2).
const STREAM_W: f64 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Profile {
    /// Paths and contours: walking trips.
    Hike,
    /// Hike plus denser relief, glaciers, passes.
    Mountain,
    /// Rivers and lakes first; no contours, lighter roads.
    Water,
    /// Roads by class; no contours.
    Bike,
}

impl Profile {
    /// Guesses the profile from the GPX track <type>.
    pub fn from_activity(activity: Option<&str>) -> Profile {
        let a = activity.unwrap_or("").to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| a.contains(w));
        if has(&[
            "kayak", "canoe", "row", "raft", "boat", "sail", "paddl", "swim",
        ]) {
            Profile::Water
        } else if has(&["cycl", "bik", "ride"]) {
            Profile::Bike
        } else if has(&["mountain", "alpin", "climb", "ski"]) {
            Profile::Mountain
        } else {
            Profile::Hike
        }
    }

    pub fn contours(self) -> bool {
        matches!(self, Profile::Hike | Profile::Mountain)
    }

    /// Minimum spacing between contours, in logical pixels.
    pub fn contour_spacing(self) -> f64 {
        if self == Profile::Mountain { 5.0 } else { 8.0 }
    }

    /// Whether streams (not only rivers and canals) are drawn at zoom `z`.
    /// Streams matter in the mountains and are often rivers tagged as
    /// streams; only at small scales they would be noise.
    pub fn streams(self, z: f64) -> bool {
        z >= 10.0
    }

    /// Whether highway=track (dirt and forest roads) is drawn at zoom `z`:
    /// the way in on foot or by bike, not on a river trip.
    pub fn tracks(self, z: f64) -> bool {
        self != Profile::Water && z >= 10.5
    }

    /// The OSM waterway classes drawn and labelled at zoom `z`.
    pub fn waterways(self, z: f64) -> &'static [&'static str] {
        if self.streams(z) {
            &["river", "canal", "stream"]
        } else {
            &["river", "canal"]
        }
    }
}

/// Everything the style draws on top of the base tiles.
pub struct Overlays {
    pub track: Value,
    pub contours: Option<Value>,
    pub furniture: Value,
    /// Railways from Overpass; None draws the tiles' (generalised) ones.
    pub rail: Option<Value>,
    /// River label lines (labels.rs); None labels the tiles' river lines.
    pub rivers: Option<Value>,
    /// Streams and unnamed rivers and canals from Overpass (the tiles have
    /// them only from zoom 13 and 12); None draws the tiles' ones.
    pub waterlines: Option<Value>,
    /// highway=track from Overpass (the tiles have it only from zoom 14);
    /// None draws the tiles' ones.
    pub tracks: Option<Value>,
}

/// The local name; with `lang`, the name in it, else English, else Latin
/// script, else the local name.
fn name(lang: Option<&str>) -> Value {
    match lang {
        None => json!(["get", "name"]),
        Some(l) => json!([
            "coalesce",
            ["get", format!("name:{l}")],
            ["get", "name:en"],
            ["get", "name:latin"],
            ["get", "name"]
        ]),
    }
}

fn geojson(data: &Value) -> Value {
    json!({ "type": "geojson", "data": data, "tolerance": 0.2 })
}

fn line(id: &str, layer: &str, filter: Value, color: &str, width: f64) -> Value {
    json!({
        "id": id, "type": "line", "source": "omt", "source-layer": layer, "filter": filter,
        "layout": { "line-cap": "round", "line-join": "round" },
        "paint": { "line-color": color, "line-width": width },
    })
}

fn dashed(mut l: Value, dash: &[f64]) -> Value {
    l["paint"]["line-dasharray"] = json!(dash);
    l["layout"]["line-cap"] = json!("butt");
    l
}

fn class_in(classes: &[&str]) -> Value {
    json!(["match", ["get", "class"], classes, true, false])
}

pub fn build(frame: &Frame, profile: Profile, lang: Option<&str>, ov: &Overlays) -> Value {
    let z = frame.zoom();
    let mut sources = json!({
        "omt": { "type": "vector", "url": TILES },
        "track": geojson(&ov.track),
        "furniture": geojson(&ov.furniture),
    });
    let mut layers = vec![
        json!({ "id": "background", "type": "background", "paint": { "background-color": BG } }),
    ];

    // Ice.
    if matches!(profile, Profile::Mountain | Profile::Hike) {
        let ice = json!(["==", ["get", "class"], "ice"]);
        layers.push(json!({
            "id": "glacier", "type": "fill", "source": "omt", "source-layer": "landcover",
            "filter": ice, "paint": { "fill-color": GLACIER_FILL },
        }));
        layers.push(dashed(
            line("glacier-edge", "landcover", ice, GLACIER_EDGE, 0.8),
            &[3.0, 2.0],
        ));
    }

    // Relief.
    if let Some(c) = &ov.contours {
        sources["contours"] = geojson(c);
        layers.push(json!({
            "id": "contour", "type": "line", "source": "contours", "filter": ["!", ["get", "index"]],
            "layout": { "line-join": "round" },
            "paint": { "line-color": CONTOUR, "line-width": 0.55 },
        }));
        layers.push(json!({
            "id": "contour-index", "type": "line", "source": "contours", "filter": ["get", "index"],
            "layout": { "line-join": "round" },
            "paint": { "line-color": CONTOUR_INDEX, "line-width": 1.0 },
        }));
    }

    // Rivers and streams. Streams are thinner, so that a river mapped as a
    // stream still reads as a lesser watercourse, not as nothing.
    let rivers = profile.waterways(z);
    let tiled: &[&str] = if ov.waterlines.is_some() {
        &["river", "canal"]
    } else {
        rivers
    };
    let width = json!([
        "match",
        ["get", "class"],
        "river",
        1.6,
        "canal",
        1.2,
        STREAM_W
    ]);
    if let Some(w) = &ov.waterlines {
        sources["waterlines"] = geojson(w);
        for (id, intermittent) in [("waterline", false), ("waterline-intermittent", true)] {
            let mut l = json!({
                "id": id, "type": "line", "source": "waterlines",
                "filter": ["==", ["get", "intermittent"], intermittent],
                "layout": { "line-cap": "round", "line-join": "round" },
                "paint": { "line-color": WATER_LINE, "line-width": width },
            });
            if intermittent {
                l = dashed(l, &[4.0, 2.0]);
            }
            layers.push(l);
        }
    }
    let flowing = json!(["all", class_in(tiled), ["!=", ["get", "brunnel"], "tunnel"]]);
    let mut l = line(
        "waterway",
        "waterway",
        json!(["all", flowing, ["!=", ["get", "intermittent"], 1]]),
        WATER_LINE,
        0.0,
    );
    l["paint"]["line-width"] = width.clone();
    layers.push(l);
    let mut l = line(
        "waterway-intermittent",
        "waterway",
        json!(["all", flowing, ["==", ["get", "intermittent"], 1]]),
        WATER_LINE,
        0.0,
    );
    l["paint"]["line-width"] = width;
    layers.push(dashed(l, &[4.0, 2.0]));

    // Water areas above the waterway lines, contours and glaciers: rivers
    // in OSM run on through lakes and wide rivers as centrelines, and a lake
    // reads as a lake only without them.
    layers.push(json!({
        "id": "water", "type": "fill", "source": "omt", "source-layer": "water",
        "filter": ["!=", ["get", "brunnel"], "tunnel"],
        "paint": { "fill-color": WATER_FILL, "fill-antialias": true },
    }));
    layers.push(line(
        "water-edge",
        "water",
        json!(["!=", ["get", "brunnel"], "tunnel"]),
        WATER_EDGE,
        0.6,
    ));

    // Borders.
    layers.push(dashed(
        line(
            "border",
            "boundary",
            json!([
                "all",
                ["==", ["get", "admin_level"], 2],
                ["!=", ["get", "maritime"], 1]
            ]),
            BORDER,
            1.0,
        ),
        &[6.0, 2.0, 1.0, 2.0],
    ));

    // Roads, heaviest last so they win at junctions.
    let road = if profile == Profile::Water {
        "#6a6a6a"
    } else {
        ROAD
    };
    let k = if profile == Profile::Bike { 1.25 } else { 1.0 };
    let trails = matches!(profile, Profile::Hike | Profile::Mountain);
    if trails && z >= 12.5 {
        layers.push(dashed(
            line("path", "transportation", class_in(&["path"]), road, 0.7),
            &[2.0, 2.0],
        ));
    }
    // Tracks: dashed, so a dirt road never reads as a paved one.
    if profile.tracks(z) {
        let mut l = dashed(
            line(
                "track-road",
                "transportation",
                class_in(&["track"]),
                road,
                TRACK_W * k,
            ),
            &[4.0, 2.0],
        );
        if let Some(t) = &ov.tracks {
            sources["tracks"] = geojson(t);
            l["source"] = json!("tracks");
            let o = l.as_object_mut().unwrap();
            o.remove("source-layer");
            o.remove("filter");
        }
        layers.push(l);
    }
    if z >= 11.0 {
        layers.push(line(
            "minor",
            "transportation",
            class_in(&["minor", "service"]),
            road,
            0.7 * k,
        ));
    }
    layers.push(line(
        "tertiary",
        "transportation",
        class_in(&["tertiary"]),
        road,
        1.0 * k,
    ));
    layers.push(line(
        "secondary",
        "transportation",
        class_in(&["secondary"]),
        road,
        1.3 * k,
    ));
    layers.push(line(
        "primary",
        "transportation",
        class_in(&["primary", "trunk"]),
        road,
        1.7 * k,
    ));
    layers.push(line(
        "motorway",
        "transportation",
        class_in(&["motorway"]),
        road,
        2.2 * k,
    ));

    // Railways above roads and heavier than them: a station is how one
    // gets to the route, so the line has to stand out. The classic
    // black-and-white symbol: a black line with white dashes inside.
    let (mut rail, mut rail_dash) = match &ov.rail {
        Some(r) => {
            sources["rail"] = geojson(r);
            let mut l = line("rail", "", json!(["!", ["get", "tunnel"]]), INK, RAIL_W);
            l["source"] = json!("rail");
            l.as_object_mut().unwrap().remove("source-layer");
            let mut d = l.clone();
            d["id"] = json!("rail-dash");
            d["paint"]["line-color"] = json!(BG);
            d["paint"]["line-width"] = json!(RAIL_DASH_W);
            (l, d)
        }
        None => {
            let rail = class_in(&["rail"]);
            (
                line(
                    "rail",
                    "transportation",
                    json!(["all", rail, ["!=", ["get", "service"], "yard"]]),
                    INK,
                    RAIL_W,
                ),
                line("rail-dash", "transportation", rail, BG, RAIL_DASH_W),
            )
        }
    };
    rail["layout"]["line-cap"] = json!("butt");
    rail_dash = dashed(rail_dash, &[3.0, 3.0]);
    layers.push(rail);
    layers.push(rail_dash);

    // The route: other days faint, then a white casing and the red line.
    layers.push(json!({
        "id": "route-other", "type": "line", "source": "track", "filter": ["all", ["==", ["get", "kind"], "day"], ["!", ["get", "active"]]],
        "layout": { "line-cap": "round", "line-join": "round" },
        "paint": { "line-color": TRACK_OTHER, "line-width": 2.0 },
    }));
    let active = json!(["all", ["==", ["get", "kind"], "day"], ["get", "active"]]);
    layers.push(json!({
        "id": "route-casing", "type": "line", "source": "track", "filter": active,
        "layout": { "line-cap": "round", "line-join": "round" },
        "paint": { "line-color": HALO, "line-width": 6.0 },
    }));
    layers.push(json!({
        "id": "route", "type": "line", "source": "track", "filter": active,
        "layout": { "line-cap": "round", "line-join": "round" },
        "paint": { "line-color": TRACK, "line-width": 3.0 },
    }));

    // Settlement dots.
    let mut places = vec!["city", "town"];
    if z >= 8.5 {
        places.push("village");
    }
    if z >= 11.5 {
        places.push("hamlet");
    }
    let place_filter = class_in(&places);
    layers.push(json!({
        "id": "place-dot", "type": "circle", "source": "omt", "source-layer": "place", "filter": place_filter,
        "paint": {
            "circle-color": INK,
            "circle-radius": ["match", ["get", "class"], "city", 4.5, "town", 3.5, "village", 2.6, 2.0],
            "circle-stroke-color": HALO, "circle-stroke-width": 1.0,
        },
    }));

    // Start, finish and camps sit above everything but labels.
    layers.push(json!({
        "id": "endpoints", "type": "circle", "source": "track", "filter": ["match", ["get", "kind"], ["start", "finish"], true, false],
        "paint": {
            "circle-radius": 4.5,
            "circle-color": ["match", ["get", "kind"], "start", HALO, TRACK],
            "circle-stroke-color": ["match", ["get", "kind"], "start", TRACK, HALO],
            "circle-stroke-width": 2.0,
        },
    }));
    layers.push(json!({
        "id": "camp", "type": "circle", "source": "track", "filter": ["==", ["get", "kind"], "camp"],
        "paint": { "circle-radius": 7.0, "circle-color": HALO, "circle-stroke-color": TRACK, "circle-stroke-width": 1.6 },
    }));

    // Labels, lowest priority first: MapLibre places upper layers first.
    let halo = |color: &str| json!({ "text-color": color, "text-halo-color": HALO, "text-halo-width": 1.6, "text-halo-blur": 0.3 });
    if ov.contours.is_some() {
        layers.push(json!({
            "id": "contour-label", "type": "symbol", "source": "contours", "filter": ["get", "index"],
            "layout": {
                "symbol-placement": "line", "symbol-spacing": 250, "text-max-angle": 60,
                "text-field": ["to-string", ["get", "ele"]], "text-font": [REGULAR], "text-size": 9,
                "text-padding": 4,
            },
            "paint": halo(CONTOUR_INDEX),
        }));
    }
    // River names go beside the river, so a route along it stays unbroken,
    // and along its smoothed trend when we have one (see labels.rs): on the
    // raw line meandering rivers find no place for a word.
    let mut river_label = json!({
        "id": "waterway-label", "type": "symbol", "source": "omt", "source-layer": "waterway",
        "filter": class_in(rivers),
        "layout": {
            "symbol-placement": "line", "symbol-spacing": 250, "text-max-angle": 60,
            "text-offset": [0, -0.85],
            "text-field": name(lang), "text-font": [ITALIC],
            "text-size": ["match", ["get", "class"], "stream", 10, 11.5], "text-letter-spacing": 0.05,
        },
        "paint": halo(WATER_TEXT),
    });
    if let Some(r) = &ov.rivers {
        sources["river-labels"] = geojson(r);
        river_label["source"] = json!("river-labels");
        river_label.as_object_mut().unwrap().remove("source-layer");
        river_label["layout"]["symbol-spacing"] = json!(400);
        river_label["layout"]["text-max-angle"] = json!(25);
    }
    layers.push(river_label);
    layers.push(json!({
        "id": "water-label", "type": "symbol", "source": "omt", "source-layer": "water_name",
        "filter": ["match", ["geometry-type"], ["Point", "MultiPoint"], true, false],
        "layout": {
            "text-field": name(lang), "text-font": [ITALIC], "text-max-width": 7,
            "text-size": ["match", ["get", "class"], ["ocean", "sea"], 14, ["bay", "strait"], 12, 11.5],
            "text-letter-spacing": ["match", ["get", "class"], ["ocean", "sea"], 0.15, 0.05],
        },
        "paint": halo(WATER_TEXT),
    }));
    // Lakes big enough to have a centerline are labelled along it.
    layers.push(json!({
        "id": "water-label-line", "type": "symbol", "source": "omt", "source-layer": "water_name",
        "filter": ["match", ["geometry-type"], ["LineString", "MultiLineString"], true, false],
        "layout": {
            "symbol-placement": "line-center", "text-max-angle": 60,
            "text-field": name(lang), "text-font": [ITALIC],
            "text-size": ["match", ["get", "class"], ["ocean", "sea"], 14, 12.5],
            "text-letter-spacing": ["match", ["get", "class"], ["ocean", "sea"], 0.15, 0.08],
        },
        "paint": halo(WATER_TEXT),
    }));
    if matches!(profile, Profile::Hike | Profile::Mountain) {
        let peaks = class_in(&["peak", "volcano"]);
        layers.push(json!({
            "id": "peak-mark", "type": "symbol", "source": "omt", "source-layer": "mountain_peak", "filter": peaks,
            "layout": {
                "text-field": "▲", "text-font": [REGULAR], "text-size": 9,
                "symbol-sort-key": ["get", "rank"], "text-padding": 0,
            },
            "paint": { "text-color": INK },
        }));
        layers.push(json!({
            "id": "peak-label", "type": "symbol", "source": "omt", "source-layer": "mountain_peak",
            "filter": ["all", peaks, ["has", "name"]],
            "layout": {
                "text-field": ["format", name(lang), {}, "\n", {}, ["to-string", ["get", "ele"]], { "font-scale": 0.85 }],
                "text-font": [REGULAR], "text-size": 10, "text-max-width": 8,
                "text-variable-anchor": ["left", "right", "top", "bottom"], "text-radial-offset": 0.7,
                "symbol-sort-key": ["get", "rank"],
            },
            "paint": halo(INK),
        }));
        layers.push(json!({
            "id": "pass-label", "type": "symbol", "source": "omt", "source-layer": "mountain_peak",
            "filter": ["all", class_in(&["saddle"]), ["has", "name"]],
            "layout": {
                "text-field": ["format", ")(", { "font-scale": 1.1 }, "\n", {}, name(lang), {}],
                "text-font": [REGULAR], "text-size": 9.5, "text-max-width": 8,
            },
            "paint": halo(INK),
        }));
    }
    let place_size = json!([
        "match",
        ["get", "class"],
        "city",
        15,
        "town",
        13,
        "village",
        11.5,
        10
    ]);
    layers.push(json!({
        "id": "place-label", "type": "symbol", "source": "omt", "source-layer": "place", "filter": place_filter,
        "layout": {
            "text-field": name(lang),
            "text-font": ["match", ["get", "class"], "city", ["literal", [BOLD]], ["literal", [REGULAR]]],
            "text-size": place_size, "text-max-width": 9,
            "text-variable-anchor": ["left", "right", "top", "bottom", "top-left", "bottom-left", "top-right", "bottom-right"],
            "text-radial-offset": 0.55, "text-justify": "auto",
            "symbol-sort-key": ["match", ["get", "class"], "city", 0, "town", 1, "village", 2, 3],
        },
        "paint": halo(INK),
    }));
    layers.push(json!({
        "id": "camp-label", "type": "symbol", "source": "track", "filter": ["==", ["get", "kind"], "camp"],
        "layout": {
            "text-field": ["to-string", ["get", "n"]], "text-font": [BOLD], "text-size": 9.5,
            "text-allow-overlap": true, "text-ignore-placement": true,
        },
        "paint": { "text-color": TRACK },
    }));

    // Scale bar and attribution: always drawn, never displaced.
    layers.push(json!({
        "id": "furniture-bg", "type": "fill", "source": "furniture",
        "filter": ["match", ["geometry-type"], ["Polygon"], true, false],
        "paint": { "fill-color": HALO, "fill-opacity": 0.85 },
    }));
    layers.push(json!({
        "id": "furniture-line", "type": "line", "source": "furniture",
        "filter": ["match", ["geometry-type"], ["LineString", "MultiLineString"], true, false],
        "layout": { "line-cap": "butt" },
        "paint": { "line-color": INK, "line-width": 1.5 },
    }));
    layers.push(json!({
        "id": "furniture-text", "type": "symbol", "source": "furniture",
        "filter": ["match", ["geometry-type"], ["Point"], true, false],
        "layout": {
            "text-field": ["get", "text"], "text-font": [REGULAR],
            "text-size": ["coalesce", ["get", "size"], 10], "text-anchor": ["get", "anchor"], "text-max-width": 100,
            "text-allow-overlap": true, "text-ignore-placement": true,
        },
        "paint": { "text-color": ["coalesce", ["get", "color"], INK], "text-halo-color": HALO, "text-halo-width": 1.5 },
    }));

    json!({ "version": 8, "name": "tracksketch", "sources": sources, "glyphs": GLYPHS, "layers": layers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_from_activity() {
        assert_eq!(Profile::from_activity(Some("kayaking")), Profile::Water);
        assert_eq!(Profile::from_activity(Some("cycling")), Profile::Bike);
        assert_eq!(Profile::from_activity(Some("hiking")), Profile::Hike);
        assert_eq!(Profile::from_activity(None), Profile::Hike);
    }
}
