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

── Output layout ────────────────────────────────────────────────────────────
data/
  <project-slug>/
    project.json    # name, production_type, budget config  (not in the
                     # original 6-file list, but there is nowhere else to
                     # put project-level metadata — flagging this addition)
    persons.json     # this production's roster (admin/clients/dept staff)
    episodes.json
    sequences.json
    shots.json
    assets.json
    tasks.json       # fully resolved: schedule, status cascade, comments,
                      # timesheets, preview paths — no randomness left for
                      # the loader to interpret differently on re-runs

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
N_PER_DEPARTMENT = 10
N_EPISODES = 1
N_SEQUENCES = 1
N_SHOTS = 50

# Must match department names that already exist in the target Zou instance
# (this script does not create departments, matching the original script's
# assumption that gazu.person.all_departments() is pre-seeded).
DEPARTMENTS = ["Storyboard", "Layout", "Animation", "Rendering", "Compositing"]

WITH_PREVIEWS = True
MAX_DAILY_MINUTES = 720  # 12 hours
SHOT_INTERVAL_DAYS = 7

TASK_SCHEDULE = {
    "Storyboard":  {"start_offset": 0,  "duration": 7},
    "Layout":      {"start_offset": 7,  "duration": 7},
    "Animation":   {"start_offset": 14, "duration": 14},
    "Rendering":   {"start_offset": 28, "duration": 7},
    "Compositing": {"start_offset": 35, "duration": 7},
}
PIPELINE_ORDER = ["Storyboard", "Layout", "Animation", "Rendering", "Compositing"]
TASK_DEPARTMENT_MAP = {name: name for name in PIPELINE_ORDER}

ASSET_CATALOG = [
    ("Characters", "Lama"),
    ("Characters", "Oti"),
    ("Characters", "Pingoo"),
    ("Environment", "Mine"),
    ("Environment", "Pool"),
    ("Environment", "Railroad"),
    ("Environment", "Oil Machine"),
    ("FX", "Smoke"),
    ("FX", "Wind"),
    ("Props", "Berry"),
    ("Props", "Flower"),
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

fake = Faker()


def slugify(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


def _shot_index(shot_name: str) -> int:
    try:
        return int(shot_name[2:])
    except (ValueError, IndexError):
        return 0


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
def generate_structure():
    episodes = [{"name": f"E{i:05d}"} for i in range(N_EPISODES)]

    sequences = [
        {"name": f"SQ{i:05d}", "episode": ep["name"]}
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

    assets = [
        {"name": asset_name, "asset_type": asset_type}
        for asset_type, asset_name in ASSET_CATALOG
    ]

    return episodes, sequences, shots, assets


# ── Tasks: schedule, status cascade, comments, timesheets ───────────────────
def _shot_status_cascade() -> dict:
    frontier_idx = random.randint(0, len(PIPELINE_ORDER) - 1)
    frontier_status = random.choices(
        ["Work In Progress", "Waiting For Approval", "Retake"], weights=[50, 40, 10]
    )[0]

    statuses = {}
    for i, name in enumerate(PIPELINE_ORDER):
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


def generate_tasks(shots: list[dict], persons: list[dict], project_start: datetime) -> list[dict]:
    artists_by_department: dict[str, list[str]] = {}
    all_artist_emails: list[str] = []
    for p in persons:
        if p["role"] in ("user", "vendor"):
            all_artist_emails.append(p["email"])
            if p["department"]:
                artists_by_department.setdefault(p["department"], []).append(p["email"])

    artist_day_budget: dict[tuple, int] = {}
    tasks = []

    for shot in shots:
        cascade = _shot_status_cascade()
        shot_offset = timedelta(days=_shot_index(shot["name"]) * SHOT_INTERVAL_DAYS)
        shot_index = _shot_index(shot["name"])

        for task_type_name in PIPELINE_ORDER:
            task_status = cascade[task_type_name]
            schedule = TASK_SCHEDULE[task_type_name]
            start = project_start + shot_offset + timedelta(days=schedule["start_offset"])
            due = start + timedelta(days=schedule["duration"])

            artist_email = _pick_artist_email(task_type_name, artists_by_department, all_artist_emails)
            timesheets, _actual_end = _generate_timesheets(artist_email, start, due, artist_day_budget)

            comments = []
            comments.append({
                "status": "Todo",
                "text": "Task created",
                "created_at": _task_datetime(start, due, 0.0, jitter_minutes=60),
            })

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
                    preview_path = _resolve_preview_path(task_type_name, shot_index)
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
                "entity_type": "shot",
                "entity_ref": {
                    "episode": shot["episode"],
                    "sequence": shot["sequence"],
                    "shot": shot["name"],
                },
                "task_type": task_type_name,
                "final_status": task_status,
                "assignee_email": artist_email,
                "start_date": start.strftime("%Y-%m-%d"),
                "due_date": due.strftime("%Y-%m-%d"),
                "estimation_minutes": schedule["duration"] * 480,
                "comments": comments,
                "timesheets": timesheets,
                "done_date": done_date,
            })

    return tasks


def _resolve_preview_path(task_type_name: str, shot_index: int) -> str | None:
    if task_type_name == "Storyboard":
        return FILE_PATHS_SB[shot_index % len(FILE_PATHS_SB)]
    if task_type_name == "Animation":
        if shot_index < len(MOVIE_PATHS_ANIMATION):
            return MOVIE_PATHS_ANIMATION[shot_index]
        return FILE_PATHS_ANIMATION[shot_index % len(FILE_PATHS_ANIMATION)]
    if task_type_name == "Rendering":
        if shot_index < len(MOVIE_PATHS_RENDER):
            return MOVIE_PATHS_RENDER[shot_index]
        return FILE_PATHS_RENDER[shot_index % len(FILE_PATHS_RENDER)]
    return None


# ── Top level ────────────────────────────────────────────────────────────────
def generate_production(index: int) -> dict:
    project_name = fake.name()
    project_start = _project_start_date()

    persons = generate_persons()
    episodes, sequences, shots, assets = generate_structure()
    tasks = generate_tasks(shots, persons, project_start)

    return {
        "slug": slugify(project_name) or f"production-{index}",
        "project": {
            "name": project_name,
            "production_type": "tvshow",
            "start_date": project_start.strftime("%Y-%m-%d"),
            "budget": {
                "name": "Production Budget",
                "description": "Labor, hardware, and license costs.",
                "currency": "USD",
                "amount": 2000000,
                "duration_days": 180,
            },
        },
        "persons": persons,
        "episodes": episodes,
        "sequences": sequences,
        "shots": shots,
        "assets": assets,
        "tasks": tasks,
    }


def write_production(production: dict) -> Path:
    folder = OUTPUT_DIR / production["slug"]
    folder.mkdir(parents=True, exist_ok=True)

    (folder / "project.json").write_text(json.dumps(production["project"], indent=2))
    for key in ("persons", "episodes", "sequences", "shots", "assets", "tasks"):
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
        print(f"Wrote {folder} "
              f"({len(production['persons'])} persons, {len(production['shots'])} shots, "
              f"{len(production['tasks'])} tasks)")


if __name__ == "__main__":
    main()