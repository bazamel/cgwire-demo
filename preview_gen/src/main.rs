//! preview_gen — render 2-second task previews for the CGWire demo
//! production, from scratch (2D vector graphics + a tiny projected-3D mesh
//! renderer), one movie per (entity, task type) of build.py's pipelines:
//!
//!   Episode   Script · Voice Over · Delivery
//!   Sequence  Previz · Editing · Color Grading
//!   Shot      Storyboard · Layout · Animation · Lighting · FX · Rendering · Compositing
//!   Asset     Concept · Modeling · Shading · Rigging
//!
//! Output: <out>/manifest.json + one .mp4 per preview + a project poster.
//! Entity names follow build.py's conventions (E00000 / SQ00000 / SH00000),
//! and the counts have build.py's meaning: --sequences is per episode,
//! --shots is per sequence. Assets are numbered and typed (character,
//! environment, prop, fx); build.py maps its asset types onto those kinds.
//! Everything is seeded, so the same arguments give the same files.

mod asset;
mod encode;
mod episode;
mod font;
mod gfx;
mod mesh;
mod scene;
mod sequence;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rayon::prelude::*;
use serde_json::{json, Map, Value};

use asset::AssetCtx;
use episode::EpisodeCtx;
use gfx::{Canvas, Rgb};
use scene::{ShotScene, Style};
use sequence::SeqCtx;

const EPISODE_TASKS: [&str; 3] = ["Script", "Voice Over", "Delivery"];
const SEQUENCE_TASKS: [&str; 3] = ["Previz", "Editing", "Color Grading"];
const SHOT_TASKS: [&str; 7] = ["Storyboard", "Layout", "Animation", "Lighting", "FX", "Rendering", "Compositing"];
const ASSET_TASKS: [&str; 4] = ["Concept", "Modeling", "Shading", "Rigging"];

const HELP: &str = "\
preview_gen — generate 2s task previews for the CGWire demo fixtures

USAGE:
    preview_gen [OPTIONS]

COUNTS (same meaning as build.py's N_EPISODES / N_SEQUENCES / N_SHOTS):
    --episodes <N>     episodes                          [default: 1]
    --sequences <N>    sequences per episode             [default: 1]
    --shots <N>        shots per sequence                [default: 10]
    --assets <N>       N assets cycling character/environment/prop/fx
    --asset-mix <MIX>  assets per kind, e.g. character:3,environment:4,prop:4,fx:2
                       [default: that mix — build.py's ASSET_CATALOG]

OUTPUT:
    --out <DIR>        output folder                     [default: previews]
    --width <PX>       frame width  (even)               [default: 1280]
    --height <PX>      frame height (even)               [default: 720]
    --fps <N>          frames per second                 [default: 24]
    --seconds <S>      preview duration                  [default: 2]
    --crf <N>          x264 quality (lower = better)     [default: 20]
    --project <NAME>   name burnt into slates            [default: El Camino]
    --seed <N>         random seed                       [default: 42]

RUNTIME:
    --jobs <N>         previews rendered in parallel     [default: CPU count]
    --ffmpeg <PATH>    ffmpeg binary                     [default: ffmpeg]
    --only <KIND>      only episode|sequence|shot|asset (repeatable)
    -h, --help         show this help
";

struct Args {
    episodes: usize,
    sequences: usize,
    shots: usize,
    assets: Vec<asset::AssetKind>,
    out: PathBuf,
    width: u32,
    height: u32,
    fps: u32,
    seconds: f32,
    crf: u32,
    project: String,
    seed: u64,
    jobs: usize,
    ffmpeg: String,
    only: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        episodes: 1,
        sequences: 1,
        shots: 10,
        assets: parse_mix(DEFAULT_MIX).expect("default mix"),
        out: PathBuf::from("previews"),
        width: 1280,
        height: 720,
        fps: 24,
        seconds: 2.0,
        crf: 20,
        project: "El Camino".into(),
        seed: 42,
        jobs: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
        ffmpeg: "ffmpeg".into(),
        only: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        if flag == "-h" || flag == "--help" {
            print!("{HELP}");
            std::process::exit(0);
        }
        let val = it.next().ok_or_else(|| format!("missing value for {flag}"))?;
        let num = |v: &str| v.parse::<u64>().map_err(|_| format!("{flag} expects a number, got '{v}'"));
        match flag.as_str() {
            "--episodes" => a.episodes = num(&val)? as usize,
            "--sequences" => a.sequences = num(&val)? as usize,
            "--shots" => a.shots = num(&val)? as usize,
            "--assets" => {
                let n = num(&val)? as usize;
                a.assets = (0..n).map(|i| asset::KIND_CYCLE[i % asset::KIND_CYCLE.len()]).collect();
            }
            "--asset-mix" => a.assets = parse_mix(&val)?,
            "--out" => a.out = PathBuf::from(val),
            "--width" => a.width = num(&val)? as u32,
            "--height" => a.height = num(&val)? as u32,
            "--fps" => a.fps = num(&val)?.max(1) as u32,
            "--seconds" => a.seconds = val.parse().map_err(|_| format!("--seconds expects a number, got '{val}'"))?,
            "--crf" => a.crf = num(&val)? as u32,
            "--project" => a.project = val,
            "--seed" => a.seed = num(&val)?,
            "--jobs" => a.jobs = num(&val)?.max(1) as usize,
            "--ffmpeg" => a.ffmpeg = val,
            "--only" => a.only.push(val),
            _ => return Err(format!("unknown option {flag} (see --help)")),
        }
    }
    if a.width < 64 || a.height < 64 || a.width % 2 == 1 || a.height % 2 == 1 {
        return Err("--width/--height must be even and at least 64".into());
    }
    if !(a.seconds > 0.0) {
        return Err("--seconds must be positive".into());
    }
    Ok(a)
}

/// Matches build.py's ASSET_CATALOG: 3 characters, 4 environments, 4 props, 2 FX.
const DEFAULT_MIX: &str = "character:3,environment:4,prop:4,fx:2";

fn parse_mix(mix: &str) -> Result<Vec<asset::AssetKind>, String> {
    let mut out = Vec::new();
    for part in mix.split(',').filter(|p| !p.trim().is_empty()) {
        let (k, n) = part.split_once(':').ok_or_else(|| format!("--asset-mix: expected kind:count, got '{part}'"))?;
        let kind = asset::AssetKind::parse(k).ok_or_else(|| format!("--asset-mix: unknown kind '{k}' (character, environment, prop, fx)"))?;
        let n: usize = n.trim().parse().map_err(|_| format!("--asset-mix: bad count in '{part}'"))?;
        out.extend(std::iter::repeat(kind).take(n));
    }
    Ok(out)
}

fn slug(s: &str) -> String {
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-")
}

#[derive(Clone)]
enum Target {
    Episode { index: usize, ep: String },
    Sequence { ep: String, seq: String },
    Shot { ep: String, seq: String, shot: String },
    Asset { index: usize, kind: asset::AssetKind, nth: usize },
}

struct Job {
    target: Target,
    task: &'static str,
    rel: String,
}

fn plan(args: &Args) -> (Vec<Job>, Value) {
    let want = |k: &str| args.only.is_empty() || args.only.iter().any(|o| o == k);
    let mut jobs = Vec::new();
    let (mut eps, mut seqs, mut shots, mut assets) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    let add = |jobs: &mut Vec<Job>, target: Target, tasks: &[&'static str], dir: String| -> Value {
        let mut previews = Map::new();
        for &task in tasks {
            let rel = format!("{dir}/{}.mp4", slug(task));
            previews.insert(task.to_string(), json!(rel));
            jobs.push(Job { target: target.clone(), task, rel });
        }
        Value::Object(previews)
    };

    for e in 0..args.episodes {
        let ep = format!("E{e:05}");
        if want("episode") {
            let p = add(&mut jobs, Target::Episode { index: e, ep: ep.clone() }, &EPISODE_TASKS, format!("episodes/{ep}"));
            eps.push(json!({"key": {"episode": ep}, "previews": p}));
        }
        for s in 0..args.sequences {
            let seq = format!("SQ{s:05}");
            if want("sequence") {
                let p = add(&mut jobs, Target::Sequence { ep: ep.clone(), seq: seq.clone() }, &SEQUENCE_TASKS, format!("sequences/{ep}/{seq}"));
                seqs.push(json!({"key": {"episode": ep, "sequence": seq}, "previews": p}));
            }
            if want("shot") {
                for h in 0..args.shots {
                    let shot = format!("SH{h:05}");
                    let p = add(
                        &mut jobs,
                        Target::Shot { ep: ep.clone(), seq: seq.clone(), shot: shot.clone() },
                        &SHOT_TASKS,
                        format!("shots/{ep}/{seq}/{shot}"),
                    );
                    shots.push(json!({"key": {"episode": ep, "sequence": seq, "shot": shot}, "previews": p}));
                }
            }
        }
    }
    if want("asset") {
        let mut seen = std::collections::HashMap::new();
        for (i, &kind) in args.assets.iter().enumerate() {
            let nth = seen.entry(kind.key()).or_insert(0usize);
            let target = Target::Asset { index: i, kind, nth: *nth };
            *nth += 1;
            let p = add(&mut jobs, target, &ASSET_TASKS, format!("assets/{i:03}_{}", kind.key()));
            assets.push(json!({"index": i, "kind": kind.key(), "previews": p}));
        }
    }

    let manifest = json!({
        "generator": "preview_gen",
        "version": 1,
        "seed": args.seed,
        "fps": args.fps,
        "seconds": args.seconds,
        "width": args.width,
        "height": args.height,
        "counts": {
            "episodes": args.episodes,
            "sequences_per_episode": args.sequences,
            "shots_per_sequence": args.shots,
            "assets": args.assets.len(),
        },
        "project": {"name": args.project, "poster": "project/poster.png"},
        "episode": eps,
        "sequence": seqs,
        "shot": shots,
        "asset": assets,
    });
    (jobs, manifest)
}

type FrameFn = Box<dyn FnMut(&mut Canvas, u32)>;

fn renderer(job: &Job, args: &Args, nframes: u32) -> FrameFn {
    let fps = args.fps as f32;
    let (seed, dur) = (args.seed, args.seconds);
    let t = move |f: u32| f as f32 / fps;
    match &job.target {
        Target::Shot { ep, seq, shot } => {
            let sc = ShotScene::new(seed, ep, seq, shot, dur);
            let style = match job.task {
                "Storyboard" => Style::Storyboard,
                "Layout" => Style::Layout,
                "Animation" => Style::Animation,
                "Lighting" => Style::Lighting,
                "FX" => Style::Fx,
                "Rendering" => Style::Render,
                _ => Style::Comp,
            };
            Box::new(move |cv, f| sc.render(cv, style, f, nframes, fps))
        }
        Target::Asset { index, kind, nth } => {
            let a = AssetCtx::new(seed, *index, *kind, *nth, &args.project);
            let task = job.task;
            Box::new(move |cv, f| match task {
                "Concept" => a.draw_concept(cv, t(f)),
                "Modeling" => a.draw_modeling(cv, t(f), 1001 + f),
                "Shading" => a.draw_shading(cv, t(f), 1001 + f),
                _ => a.draw_rigging(cv, t(f), 1001 + f),
            })
        }
        Target::Sequence { ep, seq } => {
            let names: Vec<String> = (0..args.shots.max(1)).map(|h| format!("SH{h:05}")).collect();
            let s = SeqCtx::new(seed, ep, seq, &names, &args.project, dur);
            let task = job.task;
            Box::new(move |cv, f| match task {
                "Previz" => s.draw_previz(cv, f, nframes, fps),
                "Editing" => s.draw_editing(cv, f, nframes, fps),
                _ => s.draw_grading(cv, f, nframes, fps),
            })
        }
        Target::Episode { index, ep } => {
            let e = EpisodeCtx::new(seed, *index, ep, &args.project, dur);
            let task = job.task;
            Box::new(move |cv, f| match task {
                "Script" => e.draw_script(cv, t(f)),
                "Voice Over" => e.draw_voice_over(cv, t(f)),
                _ => e.draw_delivery(cv, t(f), f),
            })
        }
    }
}

fn run_job(job: &Job, args: &Args, codec: &[String]) -> Result<(), String> {
    let path = args.out.join(&job.rel);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let nframes = ((args.fps as f32 * args.seconds).round() as u32).max(2);
    let mut draw = renderer(job, args, nframes);
    let mut cv = Canvas::new(args.width, args.height);
    let mut enc = encode::Encoder::spawn(&args.ffmpeg, codec, args.crf, &path, args.width, args.height, args.fps)?;
    for f in 0..nframes {
        cv.reset();
        cv.clear(Rgb::BLACK);
        draw(&mut cv, f);
        enc.write(cv.pm.data())?;
    }
    enc.finish()
}

fn render_poster(args: &Args, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let sc = ShotScene::new(args.seed, "E00000", "SQ00000", "SH00000", args.seconds);
    let mut cv = Canvas::new(args.width, args.height);
    sc.draw_at(&mut cv, Style::Comp, 0.5, args.seconds * 0.5, 1001, false, 0);
    let title = args.project.to_uppercase();
    let size = 110.0;
    let w = Canvas::text_width(&title, size);
    cv.text_w(&title, (gfx::VW - w) / 2.0 + 4.0, 404.0, size, 16.0, Rgb::BLACK, 0.45);
    cv.text_w(&title, (gfx::VW - w) / 2.0, 400.0, size, 12.0, Rgb::WHITE, 0.95);
    cv.pm.save_png(path).map_err(|e| e.to_string())
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };
    let codec = match encode::detect_codec(&args.ffmpeg) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = std::fs::create_dir_all(&args.out) {
        eprintln!("error: cannot create {}: {e}", args.out.display());
        std::process::exit(1);
    }

    let (jobs, manifest) = plan(&args);
    let total = jobs.len();
    println!(
        "Rendering {total} previews ({}x{}, {}s @ {}fps, {}) into {} on {} threads…",
        args.width, args.height, args.seconds, args.fps, codec[1], args.out.display(), args.jobs
    );
    let started = Instant::now();
    let done = AtomicUsize::new(0);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(args.jobs).build().expect("thread pool");
    let failures: Vec<String> = pool.install(|| {
        jobs.par_iter()
            .filter_map(|job| {
                let res = run_job(job, &args, &codec);
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                match res {
                    Ok(()) => {
                        println!("  [{n:>4}/{total}] {}", job.rel);
                        None
                    }
                    Err(e) => {
                        eprintln!("  [{n:>4}/{total}] FAILED {}: {e}", job.rel);
                        Some(format!("{}: {e}", job.rel))
                    }
                }
            })
            .collect()
    });

    if let Err(e) = render_poster(&args, &args.out.join("project/poster.png")) {
        eprintln!("could not write poster: {e}");
    }
    let manifest_path = args.out.join("manifest.json");
    match serde_json::to_string_pretty(&manifest) {
        Ok(s) => {
            if let Err(e) = std::fs::write(&manifest_path, s) {
                eprintln!("could not write {}: {e}", manifest_path.display());
            }
        }
        Err(e) => eprintln!("could not serialise manifest: {e}"),
    }

    println!(
        "Done: {} ok, {} failed in {:.1}s. Manifest: {}",
        total - failures.len(),
        failures.len(),
        started.elapsed().as_secs_f32(),
        manifest_path.display()
    );
    if !failures.is_empty() {
        std::process::exit(1);
    }
}
