//! OSM data the vector tiles generalise away at small scales, from Overpass.
//!
//! OpenMapTiles keeps only main railway lines below zoom 10, so a branch line
//! next to the route vanishes from a whole-trip map. Overpass has them all.

use crate::frame::{self, Frame};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};

/// The default Overpass server (`--overpass` gives others).
pub const ENDPOINT: &str = "https://overpass-api.de/api/interpreter";
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

/// FNV-1a: a stable cache key (std's hasher may change between releases).
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

/// The frame's bbox as Overpass (south,west,north,east), rounded outwards to
/// 0.01° so that nearby frames share a cached answer.
fn bbox(f: &Frame) -> String {
    let (x0, y0, x1, y1) = f.grown(0.02);
    let down = |v: f64| (v * 100.0).floor() / 100.0;
    let up = |v: f64| (v * 100.0).ceil() / 100.0;
    format!(
        "{},{},{},{}",
        down(frame::lat(y1)),
        down(frame::lon(x0)),
        up(frame::lat(y0)),
        up(frame::lon(x1))
    )
}

/// Runs `query` on the first of `servers` that answers, cached for 30 days
/// under $XDG_CACHE_HOME/tracksketch/overpass. The cache key is the query
/// alone: every server holds the same OSM data.
fn run(query: &str, servers: &[String]) -> Result<Value> {
    let path = crate::http::cache_dir()
        .join("overpass")
        .join(format!("{:016x}.json", fnv(query)));
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < MAX_AGE);
    if fresh {
        return serde_json::from_slice(&std::fs::read(&path)?)
            .context("parse cached Overpass answer");
    }
    let mut errors = Vec::new();
    for server in servers {
        match ask(server, query) {
            Ok((answer, body)) => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).ok();
                    std::fs::write(&path, &body).ok();
                }
                return Ok(answer);
            }
            Err(e) => {
                if servers.len() > 1 {
                    eprintln!("Overpass {server} failed: {e:#}");
                }
                errors.push(e);
            }
        }
    }
    match errors.pop() {
        Some(e) if servers.len() == 1 => Err(e),
        _ => bail!("no Overpass server answered"),
    }
}

/// One server's complete answer and its raw body. A server that runs out of
/// time or memory still answers 200, with what it got so far and a remark;
/// such a partial answer is an error, not to be drawn or cached.
fn ask(server: &str, query: &str) -> Result<(Value, Vec<u8>)> {
    let body = crate::http::post_form(server, "data", query)?;
    let answer: Value =
        serde_json::from_slice(&body).with_context(|| format!("parse answer of {server}"))?;
    if let Some(remark) = answer["remark"].as_str().filter(|r| r.contains("error")) {
        bail!("{server}: {remark}");
    }
    Ok((answer, body))
}

/// Ways from an `out geom` answer that pass `keep`, as GeoJSON lines with
/// `props` of their tags as properties.
fn lines(answer: &Value, keep: impl Fn(&Value) -> bool, props: impl Fn(&Value) -> Value) -> Value {
    let features: Vec<Value> = answer["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| keep(&e["tags"]))
        .filter_map(|e| {
            let coords: Vec<[f64; 2]> = e["geometry"]
                .as_array()?
                .iter()
                .filter_map(|p| Some([p["lon"].as_f64()?, p["lat"].as_f64()?]))
                .collect();
            (coords.len() >= 2).then(|| {
                json!({
                    "type": "Feature",
                    "properties": props(&e["tags"]),
                    "geometry": { "type": "LineString", "coordinates": coords },
                })
            })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}

/// Everything taken from Overpass, in one request (one request per map
/// keeps clear of the public server's rate limits on batch runs):
///
/// - railway lines of standard and narrow gauge, without sidings, yards
///   and spurs (anything with a `service` tag): the tiles keep only main
///   lines below zoom 10;
/// - every river and canal: named ones for labels along their course,
///   unnamed ones because the tiles have them only from zoom 12;
/// - with `streams`, every stream (in the tiles only from zoom 13);
/// - with `tracks`, highway=track (in the tiles only from zoom 14).
///
/// The tiles carry the rest: areas (sea, lakes, glaciers), the road
/// backbone, settlements and peaks with their ranks, borders.
pub fn fetch(f: &Frame, streams: bool, tracks: bool, servers: &[String]) -> Result<Value> {
    let b = bbox(f);
    let waterways = if streams {
        "river|canal|stream"
    } else {
        "river|canal"
    };
    let track = if tracks {
        format!("way[\"highway\"=\"track\"]({b});")
    } else {
        String::new()
    };
    let q = format!(
        "[out:json][timeout:180];(\
         way[\"railway\"~\"^(rail|narrow_gauge)$\"][!\"service\"]({b});\
         way[\"waterway\"~\"^({waterways})$\"]({b});\
         {track});out geom;"
    );
    run(&q, servers)
}

/// The railways in a `fetch` answer.
pub fn railways(answer: &Value) -> Value {
    lines(
        answer,
        |t| t["railway"].is_string(),
        |t| json!({ "tunnel": t["tunnel"].is_string() }),
    )
}

/// The tracks in a `fetch` answer.
pub fn tracks(answer: &Value) -> Value {
    lines(answer, |t| t["highway"] == "track", |_| json!({}))
}

/// The watercourses in a `fetch` answer that the tiles lack at small
/// scales: streams, and rivers and canals without a name. Culverts are left
/// out; `class` is the waterway type, `intermittent` marks seasonal ones.
pub fn waterlines(answer: &Value) -> Value {
    lines(
        answer,
        |t| {
            let w = t["waterway"].as_str().unwrap_or_default();
            !t["tunnel"].is_string()
                && (w == "stream" || ((w == "river" || w == "canal") && !t["name"].is_string()))
        },
        |t| json!({ "class": t["waterway"], "intermittent": t["intermittent"] == "yes" }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_to_geojson() {
        let a = json!({ "elements": [
            { "type": "way", "tags": { "railway": "rail" },
              "geometry": [ { "lat": 59.3, "lon": 28.7 }, { "lat": 59.31, "lon": 28.71 } ] },
            { "type": "way", "tags": { "tunnel": "yes" }, "geometry": [ { "lat": 1.0, "lon": 2.0 } ] },
        ]});
        let g = lines(
            &a,
            |_| true,
            |t| json!({ "tunnel": t["tunnel"].is_string() }),
        );
        let f = g["features"].as_array().unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0]["geometry"]["coordinates"][1], json!([28.71, 59.31]));
        assert_eq!(f[0]["properties"]["tunnel"], json!(false));
    }

    #[test]
    fn waterlines_skip_named_rivers_and_culverts() {
        let a = json!({ "elements": [
            { "tags": { "waterway": "river", "name": "Луга" }, "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] },
            { "tags": { "waterway": "stream", "intermittent": "yes" }, "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] },
            { "tags": { "waterway": "stream", "tunnel": "culvert" }, "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] },
        ]});
        let mut a = a;
        a["elements"].as_array_mut().unwrap().push(json!(
            { "tags": { "waterway": "river" }, "geometry": [ { "lat": 0.0, "lon": 0.0 }, { "lat": 1.0, "lon": 1.0 } ] }
        ));
        let f = waterlines(&a)["features"].as_array().unwrap().clone();
        assert_eq!(f.len(), 2);
        assert_eq!(
            f[0]["properties"],
            json!({ "class": "stream", "intermittent": true })
        );
        assert_eq!(
            f[1]["properties"],
            json!({ "class": "river", "intermittent": false })
        );
    }

    #[test]
    fn stable_cache_key() {
        assert_eq!(fnv(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
