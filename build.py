"""
Step 1 of the fixture pipeline — build static JSON fixture files.

This script is fully OFFLINE: no gazu import, no network calls, no
dependency on a running Kitsu/Zou instance. It only uses Faker + the
standard library, so it is completely safe to re-run (it never touches a
database) and its output is plain, readable, diffable JSON.

── Why names, not UUIDs ────────────────────────────────────────────────────
Zou's generic CRUD endpoints (the ones gazu calls under the hood) strip
`id` out of every creation payload server-side — there is no supported way
to make the API assign a UUID you chose. So instead of trying to freeze
UUIDs, every entity here is addressed by a NATURAL KEY (an email, a project
name, an "episode/sequence/shot" path, an "asset_type/asset" pair). The
load script (step 2) resolves those natural keys to whatever UUIDs the
live database hands out on a given run and keeps an in-memory map for the
duration of the load. Reset the DB, reload these same JSON files, and you
get the exact same studio/tasks/comments/timesheets back — just under new
UUIDs, which is all Zou will ever allow.

── Task types are per entity type ──────────────────────────────────────────
Zou task types carry a `for_entity` discriminator ("Shot", "Asset",
"Sequence", "Episode"). This script now emits a pipeline for all four:

    Shot      Storyboard → Layout → Animation → Lighting → FX →
              Rendering → Compositing
    Asset     Concept → Modeling → Shading → Rigging
    Sequence  Previz → Editing → Color Grading
    Episode   Script → Voice Over → Delivery

Names are unique across entity types on purpose: the loader caches task
types by (name, for_entity), but keeping names globally unique means a
task type is never ambiguous in the UI, in a filter, or in a bug report.

── Pictures ────────────────────────────────────────────────────────────────
Shots and assets get their thumbnail from a task preview, the same way a
real production does. Two additions on top of that:

  * The project itself carries PROJECT_IMAGE_PATH. A project has no tasks,
    so it is the one picture that can't ride in on a preview file — the
    loader uploads it directly as the project avatar.
  * Episodes and sequences have no source media of their own in the fixture
    bundle, so each one borrows a shot render frame as its thumbnail. It is
    published on the FIRST task of their pipeline (Script / Previz), which
    `_status_cascade` therefore always keeps Done — an unstarted task never
    publishes a preview, and the entity would show up in Kitsu blank.

── Output layout ────────────────────────────────────────────────────────────
data/
  <project-slug>/
    project.json     # name, production_type, image, budget config  (not in
                     # the original 6-file list, but there is nowhere else
                     # to put project-level metadata — flagging this addition)
    task_types.json  # name, color, for_entity, department  (second
                     # addition: the loader has to create these before it
                     # can create tasks, and they are studio-level records,
                     # not task-level ones)
    persons.json     # this production's roster (admin/clients/dept staff)
    episodes.json
    sequences.json
    shots.json
    assets.json
    tasks.json       # fully resolved for every entity type: schedule,
                     # status cascade, comments, timesheets, preview paths
                     # — no randomness left for the loader to interpret
                     # differently on re-runs

Run it, inspect/commit the JSON, then feed a folder to load_fixtures.py.
"""

import json
import math
import random
import re
from datetime import datetime, timedelta
from pathlib import Path

from faker import Faker

# ── Configuration ────────────────────────────────────────────────────────────
OUTPUT_DIR = Path(__file__).parent / "data"

SEED = 42  # set to None for a fresh random studio every run

N_PRODUCTIONS = 1
N_PER_DEPARTMENT = 5
N_EPISODES = 1
N_SEQUENCES = 1
N_SHOTS = 10

# Must match department names that already exist in the target Zou instance
# (this script does not create departments, matching the original script's
# assumption that gazu.person.all_departments() is pre-seeded).
DEPARTMENTS = ["Concept", "Layout", "Animation", "FX", "Compositing"]

WITH_PREVIEWS = True
MAX_DAILY_MINUTES = 720  # 12 hours

# How far apart consecutive entities of the same type start, in days.
ENTITY_INTERVAL_DAYS = {
    "episode": 30,
    "sequence": 14,
    "shot": 7,
    "asset": 3,
}

# entity type in these fixtures → Zou's `for_entity` value on a task type
FOR_ENTITY = {
    "episode": "Episode",
    "sequence": "Sequence",
    "shot": "Shot",
    "asset": "Asset",
}

# The pipeline per entity type, in order. `department` must be one of
# DEPARTMENTS (used to pick a plausible assignee) or None — None means
# "assign anyone from the artist pool", which is the honest option for
# disciplines this studio does not staff as its own department.
# `start_offset`/`duration` are days, relative to the entity's own start.
TASK_TYPES = {
    "episode": [
        {"name": "Script",       "color": "#8D6E63", "department": "Concept",     "start_offset": 0,  "duration": 14},
        {"name": "Voice Over",   "color": "#7986CB", "department": None,          "start_offset": 14, "duration": 7},
        {"name": "Delivery",     "color": "#4DB6AC", "department": None,          "start_offset": 49, "duration": 7},
    ],
    "sequence": [
        {"name": "Previz",        "color": "#9CCC65", "department": "Layout",      "start_offset": 0,  "duration": 10},
        {"name": "Editing",       "color": "#FFB300", "department": None,          "start_offset": 10, "duration": 7},
        {"name": "Color Grading", "color": "#EC407A", "department": "Compositing", "start_offset": 17, "duration": 7},
    ],
    "shot": [
        {"name": "Storyboard",   "color": "#43A047", "department": "Concept",     "start_offset": 0,  "duration": 7},
        {"name": "Layout",       "color": "#00B2B2", "department": "Layout",      "start_offset": 7,  "duration": 7},
        {"name": "Animation",    "color": "#5F4B8B", "department": "Animation",   "start_offset": 14, "duration": 14},
        {"name": "Lighting",     "color": "#FDD835", "department": None,          "start_offset": 28, "duration": 5},
        {"name": "FX",           "color": "#F06292", "department": "FX",          "start_offset": 33, "duration": 7},
        {"name": "Rendering",    "color": "#795548", "department": None,          "start_offset": 40, "duration": 4},
        {"name": "Compositing",  "color": "#3949AB", "department": "Compositing", "start_offset": 44, "duration": 7},
    ],
    "asset": [
        {"name": "Concept",      "color": "#26A69A", "department": "Concept",     "start_offset": 0,  "duration": 7},
        {"name": "Modeling",     "color": "#5C6BC0", "department": None,          "start_offset": 7,  "duration": 10},
        {"name": "Shading",      "color": "#AB47BC", "department": None,          "start_offset": 17, "duration": 7},
        {"name": "Rigging",      "color": "#EF5350", "department": "Animation",   "start_offset": 24, "duration": 7},
    ],
}

# name → department, flattened from TASK_TYPES (names are unique studio-wide)
TASK_DEPARTMENT_MAP = {
    definition["name"]: definition["department"]
    for pipeline in TASK_TYPES.values()
    for definition in pipeline
}

# Entity types whose thumbnail is a borrowed shot render frame, published on
# the first task of their own pipeline.
BORROWED_THUMBNAIL_ENTITIES = ("episode", "sequence")

ASSET_CATALOG = [
    ("Characters", "Lama", "fixtures/girafo.png"),
    ("Characters", "Oti", "fixtures/oti.png"),
    ("Characters", "Pingoo", "fixtures/pingoo.png"),
    ("Environment", "Mine", "fixtures/mine.png"),
    ("Environment", "Pool", "fixtures/pool.png"),
    ("Environment", "Railroad"),
    ("Environment", "Oil Machine"),
    ("FX", "Smoke", "fixtures/smoke.png"),
    ("FX", "Wind", "fixtures/wind.png"),
    ("Props", "Berry", "fixtures/berry.png"),
    ("Props", "Flower", "fixtures/flower.png"),
    ("Props", "Mine Cart"),
    ("Props", "Train"),
]

FILE_PATHS_SB = [
    f"fixtures/th_shots/ep01/SB/caminandes_llamigos_E01_SE{se:02d}_SH{sh:02d}.png"
    for se in range(1, 4) for sh in range(1, 12)
]
FILE_PATHS_ANIMATION = [
    f"fixtures/th_shots/ep01/Anim/caminandes_llamigos_E01_SE{se:02d}_SH{sh:02d}.png"
    for se in range(1, 4) for sh in range(1, 12)
]
FILE_PATHS_RENDER = [
    f"fixtures/th_shots/ep01/render/caminandes_llamigos_E01_SE{se:02d}_SH{sh:02d}.png"
    for se in range(1, 4) for sh in range(1, 12)
]
MOVIE_PATHS_ANIMATION = [
    f"fixtures/th_shots/ep01/Anim/caminandes_llamigos_E01_SE01_SH{sh:02d}.mp4"
    for sh in range(1, 7)
]
MOVIE_PATHS_RENDER = [
    f"fixtures/th_shots/ep01/render/caminandes_llamigos_E01_SE01_SH{sh:02d}.mp4"
    for sh in range(1, 7)
]

# Studio-level artwork. A project has no tasks, so this can't ride in on a
# preview file — the loader uploads it straight onto the project record.
PROJECT_IMAGE_PATH = "fixtures/girafo.png"

fake = Faker()


def slugify(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


def _entity_index(name: str) -> int:
    """Trailing digits of a generated name (SH00007 → 7). 0 for names
    without a numeric suffix, e.g. hand-written asset names."""
    match = re.search(r"(\d+)$", name)
    return int(match.group(1)) if match else 0


def _project_start_date() -> datetime:
    now = datetime.now()
    month = now.month - 3
    year = now.year if month > 0 else now.year - 1
    month = month if month > 0 else month + 12
    last_day = (datetime(year + (month == 12), (month % 12) + 1, 1) - timedelta(days=1)).day
    return datetime(year, month, min(now.day, last_day))


def _task_datetime(start: datetime, due: datetime, fraction: float, jitter_minutes: int = 120) -> str:
    span = (due - start).total_seconds()
    base = start + timedelta(seconds=span * fraction)
    jitter = timedelta(minutes=random.randint(0, jitter_minutes))
    return (base + jitter).strftime("%Y-%m-%dT%H:%M:%S")


# ── Task type definitions (studio-level records the loader must create) ─────
def generate_task_types() -> list[dict]:
    definitions = []
    for entity_type, pipeline in TASK_TYPES.items():
        for priority, definition in enumerate(pipeline, 1):
            definitions.append({
                "name": definition["name"],          # natural key
                "color": definition["color"],
                "for_entity": FOR_ENTITY[entity_type],
                "department": definition["department"],
                "priority": priority,
            })
    return definitions


# ── Persons ──────────────────────────────────────────────────────────────────
def generate_persons() -> list[dict]:
    """
    Build this production's roster:
    - Kitsu stays the one admin (natural key "role:admin", handled specially
      by the loader — it never creates a second admin).
    - 2 generic clients.
    - Per department: 1 supervisor, 1 manager, 20% of the remainder as
      vendors, the rest as artists ("user" role).
    """
    persons: list[dict] = []

    persons.append({"role": "admin"})

    for _ in range(2):
        persons.append(_make_person("client", department=None))

    for department in DEPARTMENTS:
        persons.append(_make_person("supervisor", department))
        persons.append(_make_person("manager", department))

        remaining = max(N_PER_DEPARTMENT - 2, 0)
        n_vendors = math.floor(remaining * 0.2)
        n_artists = remaining - n_vendors

        for _ in range(n_vendors):
            persons.append(_make_person("vendor", department))
        for _ in range(n_artists):
            persons.append(_make_person("user", department))

    return persons


def _make_person(role: str, department: str | None) -> dict:
    first_name = fake.first_name()
    last_name = fake.last_name()
    email = (
        f"{first_name.lower()}.{last_name.lower()}."
        f"{fake.unique.random_int(min=1000, max=99999)}@cg-wire.com"
    )
    return {
        "role": role,
        "first_name": first_name,
        "last_name": last_name,
        "email": email,               # natural key
        "phone": "+33 6 82 38 19 08",
        "department": department,     # name, or null
        "contract_type": "freelance" if role == "vendor" else "open-ended",
        "position": "lead" if role in ("supervisor", "manager") else "artist",
        "daily_salary": "500",
    }


# ── Structure: episodes / sequences / shots / assets ────────────────────────
def generate_structure() -> dict[str, list[dict]]:
    # Episodes and sequences have no source media of their own in the fixture
    # bundle, so they borrow a shot render frame as their thumbnail. Picked
    # here (i.e. under SEED) rather than at load time, so the same JSON always
    # produces the same studio.
    episodes = [
        {"name": f"E{i:05d}", "preview_path": random.choice(FILE_PATHS_RENDER)}
        for i in range(N_EPISODES)
    ]

    sequences = [
        {
            "name": f"SQ{i:05d}",
            "episode": ep["name"],
            "preview_path": random.choice(FILE_PATHS_RENDER),
        }
        for ep in episodes
        for i in range(N_SEQUENCES)
    ]

    shots = [
        {
            "name": f"SH{i:05d}",
            "episode": seq["episode"],
            "sequence": seq["name"],
            "nb_frames": random.randrange(20, 90, 1),
        }
        for seq in sequences
        for i in range(N_SHOTS)
    ]

    # ASSET_CATALOG rows are 2- or 3-tuples; the third element is a preview
    # image. (The old two-name unpacking here raised ValueError on every
    # 3-tuple row — fixed while we were in the neighbourhood.)
    assets = []
    for row in ASSET_CATALOG:
        assets.append({
            "name": row[1],
            "asset_type": row[0],
            "preview_path": row[2] if len(row) > 2 else None,
        })

    return {"episode": episodes, "sequence": sequences, "shot": shots, "asset": assets}


# ── Tasks: schedule, status cascade, comments, timesheets ───────────────────
def _status_cascade(pipeline_names: list[str], min_frontier: int = 0) -> dict:
    """One entity's progress through its own pipeline: everything before the
    frontier is Done, the frontier is in flight, everything after is Todo.

    `min_frontier` forces the first N tasks to be Done. Episodes and sequences
    use it because they carry their thumbnail on the first task of their
    pipeline: a task that never reaches Waiting For Approval never publishes a
    preview, and the entity would show up in Kitsu with no image."""
    last_idx = len(pipeline_names) - 1
    frontier_idx = random.randint(min(min_frontier, last_idx), last_idx)
    frontier_status = random.choices(
        ["Work In Progress", "Waiting For Approval", "Retake"], weights=[50, 40, 10]
    )[0]

    statuses = {}
    for i, name in enumerate(pipeline_names):
        if i < frontier_idx:
            statuses[name] = "Done"
        elif i == frontier_idx:
            statuses[name] = frontier_status
        else:
            statuses[name] = "Todo"
    return statuses


def _pick_artist_email(task_type_name: str, artists_by_department: dict, all_artist_emails: list) -> str:
    department_name = TASK_DEPARTMENT_MAP.get(task_type_name)
    candidates = artists_by_department.get(department_name)
    return random.choice(candidates) if candidates else random.choice(all_artist_emails)


def _generate_timesheets(artist_email: str, start: datetime, due: datetime,
                         artist_day_budget: dict) -> tuple[list[dict], datetime]:
    """
    Returns (timesheet_entries, actual_end). Mirrors the original per-day
    budget cap (MAX_DAILY_MINUTES per artist across ALL tasks), crunch days,
    and "late task" window extension — but resolved once, here, instead of
    behind a thread lock at request time.
    """
    is_late = random.random() < 0.10

    actual_end = due
    if is_late:
        added = 0
        target_extra = random.randint(1, 5)
        cursor = due + timedelta(days=1)
        while added < target_extra:
            if cursor.weekday() < 5:
                added += 1
                actual_end = cursor
            cursor += timedelta(days=1)

    working_days = []
    cursor = start
    while cursor <= actual_end:
        if cursor.weekday() < 5:
            working_days.append(cursor)
        cursor += timedelta(days=1)

    entries = []
    for work_date in working_days:
        date_str = work_date.strftime("%Y-%m-%d")
        budget_key = (artist_email, date_str)

        is_crunch = random.random() < 0.10
        if is_crunch:
            desired = random.randint(510, 720)
        else:
            raw = random.gauss(mu=420, sigma=40)
            desired = int(max(360, min(480, raw)))

        already_logged = artist_day_budget.get(budget_key, 0)
        remaining_budget = MAX_DAILY_MINUTES - already_logged
        if remaining_budget <= 0:
            continue
        duration = min(desired, remaining_budget)
        artist_day_budget[budget_key] = already_logged + duration
        entries.append({"date": date_str, "duration_minutes": duration})

    return entries, actual_end


def _entity_ref(entity_type: str, entity: dict) -> dict:
    """Natural key of the entity a task hangs off, per entity type."""
    if entity_type == "shot":
        return {
            "episode": entity["episode"],
            "sequence": entity["sequence"],
            "shot": entity["name"],
        }
    if entity_type == "sequence":
        return {"episode": entity["episode"], "sequence": entity["name"]}
    if entity_type == "episode":
        return {"episode": entity["name"]}
    return {"asset_type": entity["asset_type"], "asset": entity["name"]}


def generate_tasks(structure: dict[str, list[dict]], persons: list[dict],
                   project_start: datetime) -> list[dict]:
    artists_by_department: dict[str, list[str]] = {}
    all_artist_emails: list[str] = []
    for p in persons:
        if p["role"] in ("user", "vendor"):
            all_artist_emails.append(p["email"])
            if p["department"]:
                artists_by_department.setdefault(p["department"], []).append(p["email"])

    artist_day_budget: dict[tuple, int] = {}
    tasks = []

    for entity_type in ("episode", "sequence", "shot", "asset"):
        pipeline = TASK_TYPES[entity_type]
        pipeline_names = [d["name"] for d in pipeline]
        interval = ENTITY_INTERVAL_DAYS[entity_type]

        # Episodes and sequences hang their thumbnail off the first task of
        # their pipeline, so that task must always be finished.
        min_frontier = 1 if entity_type in BORROWED_THUMBNAIL_ENTITIES else 0

        for index, entity in enumerate(structure[entity_type]):
            cascade = _status_cascade(pipeline_names, min_frontier=min_frontier)
            entity_offset = timedelta(days=index * interval)

            for definition in pipeline:
                task_type_name = definition["name"]
                task_status = cascade[task_type_name]
                start = project_start + entity_offset + timedelta(days=definition["start_offset"])
                due = start + timedelta(days=definition["duration"])

                artist_email = _pick_artist_email(
                    task_type_name, artists_by_department, all_artist_emails
                )
                timesheets, _actual_end = _generate_timesheets(
                    artist_email, start, due, artist_day_budget
                )

                comments = [{
                    "status": "Todo",
                    "text": "Task created",
                    "created_at": _task_datetime(start, due, 0.0, jitter_minutes=60),
                }]

                if task_status != "Todo":
                    comments.append({
                        "status": "Work In Progress",
                        "text": "Started work",
                        "created_at": _task_datetime(start, due, 0.25, jitter_minutes=120),
                    })

                preview_path = None
                done_date = None

                if task_status not in ("Todo", "Work In Progress"):
                    if WITH_PREVIEWS:
                        preview_path = _resolve_preview_path(entity_type, task_type_name, entity)
                    wfa_comment = {
                        "status": "Waiting For Approval",
                        "text": "Ready for approval",
                        "created_at": _task_datetime(start, due, 0.75, jitter_minutes=120),
                    }
                    if preview_path:
                        wfa_comment["preview_path"] = preview_path
                        wfa_comment["set_as_main_preview"] = True
                    comments.append(wfa_comment)

                    if task_status == "Retake":
                        comments.append({
                            "status": "Retake",
                            "text": "Changes requested",
                            "created_at": _task_datetime(start, due, 0.85, jitter_minutes=60),
                        })
                    elif task_status == "Done":
                        done_timestamp = _task_datetime(start, due, 1.0, jitter_minutes=0)
                        comments.append({
                            "status": "Done",
                            "text": "Approved",
                            "created_at": done_timestamp,
                        })
                        done_date = done_timestamp

                tasks.append({
                    "entity_type": entity_type,
                    "entity_ref": _entity_ref(entity_type, entity),
                    "task_type": task_type_name,
                    "for_entity": FOR_ENTITY[entity_type],
                    "final_status": task_status,
                    "assignee_email": artist_email,
                    "start_date": start.strftime("%Y-%m-%d"),
                    "due_date": due.strftime("%Y-%m-%d"),
                    "estimation_minutes": definition["duration"] * 480,
                    "comments": comments,
                    "timesheets": timesheets,
                    "done_date": done_date,
                })

    return tasks


def _resolve_preview_path(entity_type: str, task_type_name: str, entity: dict) -> str | None:
    if entity_type == "shot":
        shot_index = _entity_index(entity["name"])
        if task_type_name == "Storyboard":
            return FILE_PATHS_SB[shot_index % len(FILE_PATHS_SB)]
        if task_type_name == "Animation":
            if shot_index < len(MOVIE_PATHS_ANIMATION):
                return MOVIE_PATHS_ANIMATION[shot_index]
            return FILE_PATHS_ANIMATION[shot_index % len(FILE_PATHS_ANIMATION)]
        if task_type_name in ("Lighting", "Rendering", "Compositing"):
            if task_type_name == "Rendering" and shot_index < len(MOVIE_PATHS_RENDER):
                return MOVIE_PATHS_RENDER[shot_index]
            return FILE_PATHS_RENDER[shot_index % len(FILE_PATHS_RENDER)]
        return None

    if entity_type == "asset" and task_type_name == "Concept":
        return entity.get("preview_path")

    # Episodes and sequences publish their borrowed render frame on the first
    # task of their pipeline (Script / Previz), which _status_cascade keeps
    # Done for exactly this reason. set_as_main_preview then promotes it to
    # the entity thumbnail. Only one task per entity carries a preview, so
    # loader threads can't race over which one ends up as the main preview.
    if entity_type in BORROWED_THUMBNAIL_ENTITIES:
        if task_type_name == TASK_TYPES[entity_type][0]["name"]:
            return entity.get("preview_path")
        return None

    return None


# ── Top level ────────────────────────────────────────────────────────────────
def generate_production(index: int) -> dict:
    project_name = "El Camino"

    project_start = _project_start_date()

    persons = generate_persons()
    task_types = generate_task_types()
    structure = generate_structure()
    tasks = generate_tasks(structure, persons, project_start)

    return {
        "slug": slugify(project_name) or f"production-{index}",
        "project": {
            "name": project_name,
            "production_type": "tvshow",
            "start_date": project_start.strftime("%Y-%m-%d"),
            "preview_path": PROJECT_IMAGE_PATH,
            "budget": {
                "name": "Production Budget",
                "description": "Labor, hardware, and license costs.",
                "currency": "USD",
                "amount": 2000000,
                "duration_days": 180,
            },
        },
        "persons": persons,
        "task_types": task_types,
        "episodes": structure["episode"],
        "sequences": structure["sequence"],
        "shots": structure["shot"],
        "assets": structure["asset"],
        "tasks": tasks,
    }


def write_production(production: dict) -> Path:
    folder = OUTPUT_DIR / production["slug"]
    folder.mkdir(parents=True, exist_ok=True)

    (folder / "project.json").write_text(json.dumps(production["project"], indent=2))
    for key in ("persons", "task_types", "episodes", "sequences", "shots", "assets", "tasks"):
        (folder / f"{key}.json").write_text(json.dumps(production[key], indent=2))

    return folder


def main():
    if SEED is not None:
        random.seed(SEED)
        Faker.seed(SEED)

    OUTPUT_DIR.mkdir(parents=True, exist_ok=True)

    for i in range(N_PRODUCTIONS):
        production = generate_production(i)
        folder = write_production(production)
        counts = {}
        for task in production["tasks"]:
            counts[task["entity_type"]] = counts.get(task["entity_type"], 0) + 1
        breakdown = ", ".join(f"{n} {t}" for t, n in counts.items())
        print(f"Wrote {folder} "
              f"({len(production['persons'])} persons, "
              f"{len(production['task_types'])} task types, "
              f"{len(production['shots'])} shots, "
              f"{len(production['tasks'])} tasks — {breakdown})")


if __name__ == "__main__":
    main()