# Demo Script

A python script to create a demonstration production for CGWire.

Task previews and the project poster are generated from scratch by `preview_gen` (see [Previews](#previews)).

# Purpose

This repository has two purposes:

* Allowing to make demo of the CGWire solution by starting from a non empty production.
* Giving an example of script to feed your production database when using CGWire.

# Using it

This script has two requirements. The first one is an up and runnig instance of CGWire. You can run one with Docker:

```bash
sudo docker pull cgwire/cgwire
sudo docker run -d -ti --rm -p 80:80 --name cgwire-demo cgwire/cgwire
```

The second requirement is Gazu, the Python client for the CGWire API:

```bash
pip install gazu
```

# Running the script

You can run the script by cloning this repository and run it like any Python script:

```bash
git clone git@github.com:cgwire/cgwire-demo.git
cd cgwire-demo
python demo.py
```

## Usage

```bash
cargo run --release --manifest-path preview_gen/Cargo.toml   # 1. render previews
python build.py                                              # 2. build fixtures
./stop.sh && ./reset.sh && nohup ./run.sh > run.log 2>&1 & disown
python load.py                                               # 3. load into Kitsu
```

## Previews

Task previews are generated from scratch by `preview_gen`, a small Rust tool
(needs a Rust toolchain and `ffmpeg` on the PATH). It renders a 2-second
movie per entity and task type, with simple 2D vector graphics plus a tiny
projected-3D mesh renderer for asset turntables. Each preview matches its
task type:

| Entity   | Task          | Preview                                                        |
|----------|---------------|----------------------------------------------------------------|
| Shot     | Storyboard    | held pencil panels on a board page (image sequence) + camera arrows |
| Shot     | Layout        | grey proxies, camera move, safe frames                         |
| Shot     | Animation     | interpolated playblast: walk/idle/hop cycles, HUD              |
| Shot     | Lighting      | clay materials under the shot's key/fill, cast shadows         |
| Shot     | FX            | dimmed plate + particle sim coloured by age, emitter gizmos    |
| Shot     | Rendering     | full beauty render                                             |
| Shot     | Compositing   | render + grade, vignette, flare, grain, 2.39 letterbox         |
| Asset    | Concept       | painted front/side/3-4 sheet with swatches                     |
| Asset    | Modeling      | clay + wireframe turntable, poly count                         |
| Asset    | Shading       | lookdev turntable, grey/chrome balls, colour chart             |
| Asset    | Rigging       | posed rig with joints, controls and channel box                |
| Sequence | Previz        | rough proxies cutting between shots, top-down camera map       |
| Sequence | Editing       | NLE: bin, viewer, timeline, moving playhead                    |
| Sequence | Color Grading | before/after wipe, colour wheels, RGB parade                   |
| Episode  | Script        | screenplay page scrolling in a writing app                     |
| Episode  | Voice Over    | DAW recording session with waveforms and meters                |
| Episode  | Delivery      | QC slate, SMPTE bars, leader countdown                         |

Every version of one shot or asset shows the same content at increasing
fidelity, and shots of one sequence share time of day and landscape.

```bash
cargo run --release --manifest-path preview_gen/Cargo.toml -- --help
# counts use build.py's meaning (sequences per episode, shots per sequence):
cargo run --release --manifest-path preview_gen/Cargo.toml -- \
    --episodes 2 --sequences 3 --shots 8 \
    --asset-mix character:3,environment:4,prop:4,fx:2
```

Output goes to `previews/`, with a `manifest.json` that `build.py` reads to
attach each task's preview. Rendering is seeded, so the same arguments give
the same files. The defaults match `build.py`'s defaults. If the counts
differ, `build.py` reuses previews and prints the command to run.

## TODO

- should set the studio settings (logo + name)
- should add production templates
- add more types of productions using Blender assets and shots