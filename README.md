# tracksketch

Schematic map illustrations of GPX tracks for trip reports: white paper,
blue water, dark roads, settlement dots, brown contours, a red route with
numbered camps. A static PNG, made at generation time from OpenStreetMap
and elevation data; nothing is stored but a download cache.

![A twelve-day trip in the Khibiny mountains: the red route with numbered
camps over contours, lakes, rivers, peaks and passes](docs/khibiny.png)

*A twelve-day trip in the Khibiny, `tracksketch trip.gpx` with the default
settings (mountain profile from the track type; 1200 px wide at 2×).*

    tracksketch hike.gpx                           # -> hike.png
    tracksketch -p mountain trip.gpx -o trip.png
    tracksketch --day 3 kayak.gpx                  # day 3 red, the rest grey

Options worth knowing (`--help` lists all):

- `-p, --profile hike|mountain|water|bike`: what to show. By default it
  follows the GPX `<trk><type>`: kayaking → water, cycling → bike, else hike.
- `-c, --contours auto|off|<metres>`: contour interval. `auto` picks the
  smallest of 5, 10, 20, 25, 50, 100… m that keeps lines apart on most slopes.
- `-w, --width`, `--height`, `-r, --ratio`: size in logical pixels and
  device pixels per logical pixel (default 1200 wide at 2×).
- `-l, --lang ru`: label language, falling back to English, Latin, local.
  Without it labels use OSM `name`, the local language and scale bar units are `km`/`m`.
- `--dem mapterhorn|aws`: elevation source.
- `--overpass URL`: Overpass API server, default `overpass-api.de`. Repeat
  it, or separate by commas, to try several in turn until one answers; or
  set `TRACKSKETCH_OVERPASS`, e.g. in a shell profile:

      export TRACKSKETCH_OVERPASS=https://overpass-api.de/api/interpreter,https://maps.mail.ru/osm/tools/overpass/api/interpreter,https://overpass.private.coffee/api/interpreter

- `--dump-style style.json`: the generated MapLibre style, to tweak in
  Maputnik; `--style style.json` renders it back for the same GPX.

## Input conventions

- Only tracks with a `<type>` are drawn; untyped ones (planned routes,
  leftovers) are skipped. If no track has a type, all are drawn.
- Track segments that start on the same local date (solar time at their
  longitude) form one day; untimed segments are a day each.
- Waypoints with `<type>campsite</type>` are camps, numbered by time.

## Data

- Base map: OpenMapTiles vector tiles from [OpenFreeMap](https://openfreemap.org):
  areas (sea and big lakes come as ready polygons, so coasts need no
  processing; glaciers), the road backbone, settlements and peaks with their
  ranks for label priority, borders.
- Small linear features from the [Overpass API](https://overpass-api.de),
  one request per map, because the tiles (made for web maps) drop them at
  overview scales: railway lines (tiles: main lines only below zoom 10),
  rivers and canals without a name (tiles: from zoom 12), streams from zoom
  10 (tiles: from 13), tracks (`highway=track`, dashed) from zoom 10.5
  except on river trips (tiles: from 14). Named rivers come along too, to
  letter each one along its smoothed course. Answers are cached for 30 days
  in `$XDG_CACHE_HOME/tracksketch/overpass`, whichever server gave them; a
  partial answer (the server ran out of time or memory) is not used. If no
  server gives a complete answer, no map is drawn: the same GPX always
  makes the same map. Try again later, or list more servers with `--overpass`.
- Contours: [Mapterhorn](https://mapterhorn.com) terrain tiles (Copernicus
  GLO-30 and national DEMs, Armenia included) or AWS Terrain Tiles; cached in
  `$XDG_CACHE_HOME/tracksketch`.
- Attribution is printed in the corner of every map.

## Building

    nix build                         # ./result/bin/tracksketch
    nix run . -- trip.gpx             # build and run
    nix profile install .             # put it on PATH

For development, `nix develop` gives cargo, clippy and the native libraries;
inside it `cargo build --release` works too, but that binary finds libvulkan
only through the shell's `LD_LIBRARY_PATH`. The packaged one has the Vulkan
loader in its runpath and runs anywhere on the machine.

Rendering is MapLibre Native through the `maplibre_native` crate, linked
against nixpkgs' `maplibre-native` core with `MLN_SYSTEM=1`. The crate does
not implement that mode yet (maplibre/maplibre-native-rs#310), so
`third_party/maplibre_native` is crate 0.9.0 with nixpkgs' patch
(`third_party/maplibre_native-system.patch`, from the martin package) applied;
0.9.0 matches the core commit nixpkgs builds. Drop the copy once the PR is
released and nixpkgs moves to a `core-*` tag.

Rendering needs Vulkan (a GPU driver, or Mesa's lavapipe).

## Known gaps

- Peaks and villages named only in a non-Latin script without `name:ru` or
  `name:en` keep the local script: OpenFreeMap tiles carry no transliteration.
- Large lakes and seas are labelled only when their label point is in view.
