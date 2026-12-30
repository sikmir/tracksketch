//! tracksketch: a schematic map of a GPX track, for trip reports.

mod contours;
mod dem;
mod frame;
mod http;
mod labels;
mod overlay;
mod overpass;
mod style;
mod track;

use anyhow::{Context, Result, bail};
use clap::Parser;
use frame::Frame;
use maplibre_native::{CameraUpdate, ImageRendererBuilder, LatLng};
use std::num::NonZeroU32;
use std::path::PathBuf;
use style::Profile;
use track::Trip;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// GPX files; track segments starting on the same date make a day.
    #[arg(required = true)]
    gpx: Vec<PathBuf>,
    /// Output PNG [default: <first GPX name>.png, or -dayN.png with --day].
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Map profile [default: from the GPX track type].
    #[arg(short, long)]
    profile: Option<Profile>,
    /// Draw only day N (1-based) in red, the rest of the trip in grey.
    #[arg(short, long)]
    day: Option<usize>,
    /// Width in logical pixels.
    #[arg(short, long, default_value_t = 1200)]
    width: u32,
    /// Height in logical pixels [default: from the track's shape].
    #[arg(long)]
    height: Option<u32>,
    /// Device pixels per logical pixel.
    #[arg(short, long, default_value_t = 2.0)]
    ratio: f32,
    /// Margin around the track, as a fraction of its extent.
    #[arg(long, default_value_t = 0.08)]
    pad: f64,
    /// Label language: OSM name:<lang>, falling back to English, Latin,
    /// then the local name [default: the local name, as in OSM "name"].
    #[arg(short, long)]
    lang: Option<String>,
    /// Contour interval in metres, or "auto", or "off".
    #[arg(short, long)]
    contours: Option<String>,
    /// Elevation source for contours.
    #[arg(long, value_enum, default_value_t = dem::Source::Mapterhorn)]
    dem: dem::Source,
    /// Overpass API server; repeat (or separate by commas) to try several in
    /// turn until one answers.
    #[arg(
        long = "overpass",
        value_name = "URL",
        env = "TRACKSKETCH_OVERPASS",
        value_delimiter = ',',
        default_value = overpass::ENDPOINT
    )]
    overpass: Vec<String>,
    /// Also write the generated MapLibre style (e.g. to tweak in Maputnik).
    #[arg(long)]
    dump_style: Option<PathBuf>,
    /// Render this MapLibre style instead of the generated one (e.g. one
    /// written by --dump-style and edited); the GPX still sets the frame.
    #[arg(long, conflicts_with = "dump_style")]
    style: Option<PathBuf>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let trip = Trip::load(&cli.gpx)?;
    let day = match cli.day {
        Some(0) => bail!("days are numbered from 1"),
        Some(n) if n > trip.days.len() => {
            bail!("--day {n}: the track has {} days", trip.days.len())
        }
        d => d.map(|n| n - 1),
    };
    let profile = cli
        .profile
        .unwrap_or_else(|| Profile::from_activity(trip.activity.as_deref()));

    let focus: Vec<_> = match day {
        Some(n) => trip.days[n].iter().flatten().copied().collect(),
        None => trip.points().collect(),
    };
    let frame = Frame::fit(&focus, cli.pad, cli.width, cli.height, 15.0);

    eprintln!(
        "profile: {profile:?}, {} days, zoom {:.2}, {}x{} px",
        trip.days.len(),
        frame.zoom(),
        frame.width,
        frame.height
    );
    let style = match &cli.style {
        // A dumped style carries its overlays: no contours or Overpass needed.
        Some(p) => serde_json::from_str(
            &std::fs::read_to_string(p).with_context(|| format!("read {}", p.display()))?,
        )
        .with_context(|| format!("parse {}", p.display()))?,
        None => {
            let overlays = overlays(&cli, &trip, day, profile, &frame)?;
            style::build(&frame, profile, cli.lang.as_deref(), &overlays)
        }
    };
    if let Some(p) = &cli.dump_style {
        std::fs::write(p, serde_json::to_string_pretty(&style)?)?;
    }

    let output = cli.output.clone().unwrap_or_else(|| {
        let stem = cli.gpx[0]
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        PathBuf::from(match day {
            Some(n) => format!("{stem}-day{}.png", n + 1),
            None => format!("{stem}.png"),
        })
    });
    render(&frame, cli.ratio, &style, &output)?;
    eprintln!("wrote {}", output.display());
    Ok(())
}

/// Everything drawn over the base tiles. Fails if Overpass gives no complete
/// answer: a map without its data would differ from the same map made when
/// the server is up, so none is made.
fn overlays(
    cli: &Cli,
    trip: &Trip,
    day: Option<usize>,
    profile: Profile,
    frame: &Frame,
) -> Result<style::Overlays> {
    let interval = match cli.contours.as_deref() {
        None | Some("auto") => profile.contours().then_some(None),
        Some("off") => None,
        Some(v) => Some(Some(
            v.parse::<f64>()
                .context("--contours: metres, auto or off")?,
        )),
    };
    let mut attribution = String::from("© OpenStreetMap, OpenMapTiles");
    let contours = match interval {
        Some(interval) => {
            let grid = dem::load(cli.dem, frame)?;
            let c = contours::build(grid, frame, interval, profile.contour_spacing())?;
            eprintln!("contours: {} m, index {} m", c.interval, c.index);
            attribution += &format!(", {}", cli.dem.attribution());
            Some(c.geojson)
        }
        None => None,
    };
    let z = frame.zoom();
    let a = overpass::fetch(frame, profile.streams(z), profile.tracks(z), &cli.overpass)
        .context("Overpass (no map is drawn without its data; try again later or add servers with --overpass)")?;
    Ok(style::Overlays {
        track: overlay::track(trip, day),
        contours,
        furniture: overlay::furniture(frame, cli.lang.as_deref(), &attribution),
        rail: overpass::railways(&a),
        rivers: labels::river_lines(&a, frame),
        waterlines: overpass::waterlines(&a),
        tracks: profile.tracks(z).then(|| overpass::tracks(&a)),
    })
}

fn render(frame: &Frame, ratio: f32, style: &serde_json::Value, out: &PathBuf) -> Result<()> {
    let size = |v: u32| NonZeroU32::new(v).context("zero image size");
    let mut r = ImageRendererBuilder::new()
        .with_size(size(frame.width)?, size(frame.height)?)
        .with_pixel_ratio(ratio)
        .build_static_renderer();
    r.load_style_from_json_str(serde_json::to_string(style)?)
        .wait()
        .map_err(|e| anyhow::anyhow!("load style: {e:?}"))?;
    let (lng, lat) = frame.center();
    let camera = CameraUpdate::new()
        .center(LatLng { lat, lng })
        .zoom(frame.zoom())
        .bearing(0.0)
        .pitch(0.0);
    let image = r
        .render_static(&camera)
        .map_err(|e| anyhow::anyhow!("render: {e:?}"))?;
    let mut img = image.as_image().clone();
    // A thin neat line around the map.
    let (w, h) = img.dimensions();
    let t = (ratio.round() as u32).max(1);
    let ink = image::Rgba([60, 60, 60, 255]);
    for y in 0..h {
        for x in 0..w {
            if x < t || y < t || x >= w - t || y >= h - t {
                img.put_pixel(x, y, ink);
            }
        }
    }
    img.save(out)
        .with_context(|| format!("write {}", out.display()))?;
    Ok(())
}
