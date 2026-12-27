//! GPX input: typed tracks, their segments grouped into days; campsite
//! waypoints as camps.

use anyhow::{Context, Result};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use time::OffsetDateTime;

pub type LonLat = (f64, f64);

/// One day of the trip: one or more polylines.
pub type Day = Vec<Vec<LonLat>>;

#[derive(Debug, Default)]
pub struct Trip {
    pub days: Vec<Day>,
    /// Waypoints with <type>campsite</type>, in time order when timed.
    pub camps: Vec<LonLat>,
    /// The first drawn track's <type>, e.g. hiking, kayaking, cycling.
    pub activity: Option<String>,
}

/// The local calendar day of a moment at a longitude, with the time zone
/// approximated by solar time (15° per hour): no time zone database needed,
/// and night stays between days.
fn local_day(t: OffsetDateTime, lon: f64) -> i64 {
    (t.unix_timestamp() + (lon / 15.0 * 3600.0) as i64).div_euclid(86_400)
}

/// Groups consecutive segments that start on the same local day. Untimed
/// segments are a day each.
fn group(segments: Vec<(Option<i64>, Vec<LonLat>)>) -> Vec<Day> {
    let mut days: Vec<(Option<i64>, Day)> = Vec::new();
    for (key, seg) in segments {
        match days.last_mut() {
            Some((k, day)) if key.is_some() && *k == key => day.push(seg),
            _ => days.push((key, vec![seg])),
        }
    }
    days.into_iter().map(|d| d.1).collect()
}

impl Trip {
    pub fn load(paths: &[impl AsRef<Path>]) -> Result<Trip> {
        let mut trip = Trip::default();
        let mut segments = Vec::new();
        let mut camps = Vec::new();
        let mut all = Vec::new();
        for path in paths {
            let path = path.as_ref();
            let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
            let gpx = gpx::read(BufReader::new(file))
                .with_context(|| format!("parse {}", path.display()))?;
            all.extend(gpx.tracks);
            for w in &gpx.waypoints {
                if w.type_.as_deref() == Some("campsite") {
                    let t = w.time.map(|t| OffsetDateTime::from(t).unix_timestamp());
                    camps.push((t, (w.point().x(), w.point().y())));
                }
            }
        }
        // Only tracks with a <type> are the trip; untyped ones are planned
        // routes and the like. Input with no typed track at all is taken whole.
        let typed = |t: &gpx::Track| t.type_.as_deref().is_some_and(|s| !s.trim().is_empty());
        if all.iter().any(typed) {
            all.retain(typed);
        } else {
            eprintln!("no track has a <type>: drawing all tracks");
        }
        trip.activity = all.iter().find_map(|t| t.type_.clone());
        for trk in &all {
            for seg in &trk.segments {
                let line: Vec<LonLat> = seg
                    .points
                    .iter()
                    .map(|p| (p.point().x(), p.point().y()))
                    .collect();
                if line.len() < 2 {
                    continue;
                }
                let first = &seg.points[0];
                let key = first.time.map(|t| local_day(t.into(), first.point().x()));
                segments.push((key, line));
            }
        }
        anyhow::ensure!(!segments.is_empty(), "no track points in the input");
        trip.days = group(segments);
        // Untimed camps keep file order (the sort is stable).
        camps.sort_by(|a, b| match (a.0, b.0) {
            (Some(x), Some(y)) => x.cmp(&y),
            _ => std::cmp::Ordering::Equal,
        });
        trip.camps = camps.into_iter().map(|c| c.1).collect();
        Ok(trip)
    }

    pub fn points(&self) -> impl Iterator<Item = LonLat> + '_ {
        self.days.iter().flatten().flatten().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_group_by_day() {
        let s = |k: Option<i64>| (k, vec![(0.0, 0.0), (1.0, 1.0)]);
        let days = group(vec![
            s(Some(1)),
            s(Some(1)),
            s(Some(2)),
            s(None),
            s(None),
            s(Some(2)),
        ]);
        assert_eq!(
            days.iter().map(Vec::len).collect::<Vec<_>>(),
            [2, 1, 1, 1, 1]
        );
    }

    #[test]
    fn solar_day_boundary() {
        // 22:30 UTC at 45°E is 01:30 solar time: the next day.
        let t = OffsetDateTime::from_unix_timestamp(86_400 * 10 + 22 * 3600 + 1800).unwrap();
        assert_eq!(local_day(t, 45.0), 11);
        assert_eq!(local_day(t, 0.0), 10);
    }
}
