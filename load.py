"""
Step 2 of the fixture pipeline — load static JSON fixture folders into a
live Kitsu/Zou instance via gazu.

Every entity is looked up by its NATURAL KEY before being created
(email for persons, name for projects/episodes/sequences/shots/assets/
departments/statuses, (name, for_entity) for task types, a compound path
for tasks). Nothing here ever tries to force a UUID — Zou doesn't allow
that over the API (its CRUD layer strips `id` from every creation payload;
see generate_fixtures.py's docstring for how we confirmed that). Instead:

    reset DB → run this script against the same JSON → identical studio,
    same names, same structure, same comments/timesheets — new UUIDs.

That's what "static fixtures" means here: static *content*, resolved to
live UUIDs fresh on every load.

── Pictures ────────────────────────────────────────────────────────────────
Shots, assets, episodes and sequences all get their thumbnail the same way:
a task publishes a preview file and flags it as the main preview, which Zou
promotes to the entity's thumbnail. Nothing extra to do here — it falls out
of the comment loop in _load_task().

The project image is the exception. A project has no tasks, so there is no
preview file to promote; project.json carries a `preview_path` and this
loader uploads it straight onto the project record via Zou's thumbnail
endpoint (the same endpoint gazu.person.set_avatar uses for persons —
there is no gazu wrapper for projects, so we call gazu.client.upload).

── Task types ──────────────────────────────────────────────────────────────
Task types are the one studio-level record this loader DOES create, via
gazu.task.new_task_type(name, color, for_entity), because the fixtures now
cover four entity types (Shot, Asset, Sequence, Episode) and a stock Zou
instance won't have sequence/episode pipelines seeded. They are created up
front, single-threaded, from task_types.json — never from inside the task
thread pool, so two workers can't race to create the same type.
Departments and task statuses are still assumed pre-seeded and are only
looked up.

This script is NOT non-destructive: it creates real records. It IS
idempotent — re-running it against a database that already has a given
production won't duplicate persons/projects/shots/task-types/etc., because
everything is looked up by name/email first. Tasks are looked up by
(entity, task_type) and skipped if already present, so comments/timesheets
are not re-applied on a second run against the same DB. The project image
is skipped too if the project already has one.
"""

import argparse
import json
import os
import random
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

import gazu
import requests

# ── Configuration ────────────────────────────────────────────────────────────
HOST = os.environ.get("ZOU_HOST", "http://localhost/api")
LOGIN = os.environ.get("ZOU_LOGIN", "admin@example.com")
PASSWORD = os.environ.get("ZOU_PASSWORD", "mysecretpassword")

WORKERS = 12
WITH_AVATARS = True
AVATAR_POOL_SIZE = 15
AVATAR_API_URL = "https://i.pravatar.cc/300"

# entity type in the fixtures → Zou's `for_entity` value on a task type
FOR_ENTITY = {
    "episode": "Episode",
    "sequence": "Sequence",
    "shot": "Shot",
    "asset": "Asset",
}

# ── Thread-local Kitsu clients (mirrors the original script) ────────────────
_local = threading.local()


def client():
    c = getattr(_local, "client", None)
    if c is None:
        c = gazu.client.create_client(HOST)
        gazu.log_in(LOGIN, PASSWORD, client=c)
        _local.client = c
    return c


# ── Pictures uploaded directly onto a record ────────────────────────────────
def _upload_thumbnail(route: str, record: dict, file_path: str | None) -> bool:
    """Push a picture straight onto a record via Zou's thumbnail endpoint.
    gazu.person.set_avatar is this same call with route="persons"; there is
    no gazu wrapper for projects, so we go through gazu.client.upload.

    Never fatal: a missing file or a moved endpoint prints a warning and the
    load continues — the picture is cosmetic, the studio data is not."""
    if not file_path:
        return False
    if not os.path.exists(file_path):
        print(f"Image '{file_path}' not found — skipping.")
        return False
    try:
        gazu.client.upload(f"pictures/thumbnails/{route}/{record['id']}", file_path)
        return True
    except Exception as exc:
        print(f"Could not set image for {record.get('name', record['id'])}: {exc}")
        return False


# ── Avatar pool (cosmetic only — not part of the static fixture content) ────
_avatar_pool: list[str] = []


def _build_avatar_pool():
    if not WITH_AVATARS:
        return
    for i in range(AVATAR_POOL_SIZE):
        try:
            response = requests.get(f"{AVATAR_API_URL}?u={i}", timeout=10)
            response.raise_for_status()
        except requests.RequestException as exc:
            print(f"Could not fetch avatar #{i}: {exc}")
            continue
        tmp = tempfile.NamedTemporaryFile(suffix=".png", prefix="avatar_", delete=False)
        tmp.write(response.content)
        tmp.close()
        _avatar_pool.append(tmp.name)


def _cleanup_avatar_pool():
    for path in _avatar_pool:
        if os.path.exists(path):
            os.remove(path)
    _avatar_pool.clear()


# ── Caches: natural key → live record ────────────────────────────────────────
class Registry:
    """Per-run cache mapping natural keys to the Zou records currently
    backing them. Populated lazily by find-or-create helpers below."""

    def __init__(self):
        self.persons_by_email: dict[str, dict] = {}
        self.departments_by_name: dict[str, dict] = {}
        self.task_types_by_key: dict[tuple, dict] = {}   # (name, for_entity)
        self.task_statuses_by_name: dict[str, dict] = {}
        self.asset_types_by_name: dict[str, dict] = {}
        self.projects_by_name: dict[str, dict] = {}
        self.episodes_by_key: dict[tuple, dict] = {}
        self.sequences_by_key: dict[tuple, dict] = {}
        self.shots_by_key: dict[tuple, dict] = {}
        self.assets_by_key: dict[tuple, dict] = {}


registry = Registry()
registry_lock = threading.Lock()


# ── Global, one-time setup (admin identity, departments, task types/status) ─
def ensure_admin():
    admin = gazu.person.get_person_by_email(LOGIN)
    if admin.get("first_name") == "Kitsu" and admin.get("last_name") == "":
        return admin  # already renamed by a previous run
    try:
        gazu.person.set_avatar(admin, "fixtures/fake_user/kitsu.png")
    except Exception as exc:
        print(f"Could not set admin avatar: {exc}")
    gazu.person.update_person({
        "id": admin["id"],
        "full_name": "Kitsu",
        "first_name": "Kitsu",
        "last_name": "",
    })
    return admin


def ensure_department(name: str) -> dict:
    """Departments are assumed pre-seeded in Zou, matching the original
    script's behaviour — this only looks them up, it never creates one."""
    if name in registry.departments_by_name:
        return registry.departments_by_name[name]
    for dept in gazu.person.all_departments():
        registry.departments_by_name[dept["name"]] = dept
    if name not in registry.departments_by_name:
        raise RuntimeError(
            f"Department '{name}' does not exist in this Zou instance. "
            "Departments are not created by this loader — seed them first."
        )
    return registry.departments_by_name[name]


def _task_type_key(name: str, for_entity: str | None) -> tuple:
    # Zou stores for_entity as "Shot" / "Asset" / "Sequence" / "Episode";
    # normalise so a fixture value and a server value always collide.
    return (name, str(for_entity or "Asset").strip().capitalize())


def load_task_types(task_types_data: list[dict]):
    """Find-or-create every task type in task_types.json, single-threaded,
    BEFORE any task is created. Existing types (matched on name +
    for_entity) are reused as-is: colors and priorities of a type that
    already exists are left alone."""
    for task_type in gazu.task.all_task_types():
        key = _task_type_key(task_type["name"], task_type.get("for_entity"))
        registry.task_types_by_key[key] = task_type

    created = 0
    for entry in task_types_data:
        key = _task_type_key(entry["name"], entry["for_entity"])
        if key in registry.task_types_by_key:
            continue
        registry.task_types_by_key[key] = gazu.task.new_task_type(
            entry["name"],
            color=entry.get("color", "#000000"),
            for_entity=entry["for_entity"],
        )
        created += 1
    print(f"Task types: {len(task_types_data)} in fixtures, {created} created.")


def ensure_task_type(name: str, for_entity: str) -> dict:
    key = _task_type_key(name, for_entity)
    task_type = registry.task_types_by_key.get(key)
    if task_type is None:
        raise RuntimeError(
            f"Task type '{name}' ({for_entity}) was not primed — it is "
            "missing from task_types.json."
        )
    return task_type


def load_task_statuses(tasks_data: list[dict]):
    """Statuses are pre-seeded in Zou; resolve every status the fixtures
    reference up front so the task workers only ever read the cache."""
    for status in gazu.task.all_task_statuses():
        registry.task_statuses_by_name[status["name"]] = status

    needed = {c["status"] for task in tasks_data for c in task["comments"]}
    missing = sorted(needed - set(registry.task_statuses_by_name))
    if missing:
        raise RuntimeError(
            f"Task statuses missing from this Zou instance: {', '.join(missing)}. "
            "Statuses are not created by this loader — seed them first."
        )


def ensure_task_status(name: str) -> dict:
    return registry.task_statuses_by_name[name]


def ensure_asset_type(name: str) -> dict:
    if name not in registry.asset_types_by_name:
        registry.asset_types_by_name[name] = gazu.asset.new_asset_type(name)
    return registry.asset_types_by_name[name]


# ── Persons ──────────────────────────────────────────────────────────────────
def load_persons(persons_data: list[dict]):
    for entry in persons_data:
        if entry["role"] == "admin":
            registry.persons_by_email[LOGIN] = ensure_admin()
            continue
        _ensure_person(entry)


def _ensure_person(entry: dict) -> dict:
    email = entry["email"]
    existing = registry.persons_by_email.get(email) or gazu.person.get_person_by_email(email, client=client())
    if existing:
        registry.persons_by_email[email] = existing
        return existing

    department = ensure_department(entry["department"]) if entry.get("department") else None

    try:
        person = gazu.person.new_person(
            entry["first_name"],
            entry["last_name"],
            email,
            entry["phone"],
            entry["role"],
            "",
            [department] if department else [],
            PASSWORD,
            contract_type=entry["contract_type"],
        )
        person["position"] = entry["position"]
        person["daily_salary"] = entry["daily_salary"]
        person = gazu.person.update_person(person)
    except gazu.exception.ParameterException as exc:
        message = exc.args[1] if len(exc.args) > 1 else str(exc)
        print(f"Skipping {entry['first_name']} {entry['last_name']} <{email}>: {message}")
        return None

    if _avatar_pool:
        try:
            gazu.person.set_avatar(person, random.choice(_avatar_pool))
        except Exception as exc:
            print(f"Could not set avatar for {email}: {exc}")

    registry.persons_by_email[email] = person
    return person


# ── Structure: project / episodes / sequences / shots / assets ─────────────
def load_project(project_data: dict) -> dict:
    name = project_data["name"]
    project = gazu.project.get_project_by_name(name)
    if project is None:
        project = gazu.project.new_project(name, production_type=project_data["production_type"])
    registry.projects_by_name[name] = project

    # The project picture can't come from a preview file the way shot/asset/
    # sequence/episode thumbnails do — a project has no tasks. Skipped when
    # the project already has one, so a re-run doesn't re-upload it.
    if not project.get("has_avatar") and _upload_thumbnail(
        "projects", project, project_data.get("preview_path")
    ):
        project["has_avatar"] = True

    return project


# Episodes and sequences need nothing special here: their thumbnails arrive
# with the first task of their pipeline, via add_preview + set_main_preview
# in _load_task(), exactly like shot and asset thumbnails do.
def load_episodes(project: dict, episodes_data: list[dict]):
    for entry in episodes_data:
        key = (project["id"], entry["name"])
        existing = gazu.shot.get_episode_by_name(project, entry["name"])
        episode = existing or gazu.shot.new_episode(project, entry["name"])
        registry.episodes_by_key[key] = episode


def load_sequences(project: dict, sequences_data: list[dict]):
    for entry in sequences_data:
        episode = registry.episodes_by_key[(project["id"], entry["episode"])]
        key = (project["id"], entry["episode"], entry["name"])
        existing = gazu.shot.get_sequence_by_name(project, entry["name"], episode=episode)
        sequence = existing or gazu.shot.new_sequence(project, entry["name"], episode=episode)
        registry.sequences_by_key[key] = sequence


def load_shots(project: dict, shots_data: list[dict]):
    for entry in shots_data:
        sequence = registry.sequences_by_key[(project["id"], entry["episode"], entry["sequence"])]
        key = (project["id"], entry["episode"], entry["sequence"], entry["name"])
        existing = gazu.shot.get_shot_by_name(sequence, entry["name"])
        shot = existing or gazu.shot.new_shot(
            project, sequence, entry["name"], nb_frames=entry["nb_frames"]
        )
        registry.shots_by_key[key] = shot


def load_assets(project: dict, assets_data: list[dict]):
    for entry in assets_data:
        asset_type = ensure_asset_type(entry["asset_type"])
        key = (project["id"], entry["asset_type"], entry["name"])
        existing = gazu.asset.get_asset_by_name(project, entry["name"], asset_type=asset_type)
        asset = existing or gazu.asset.new_asset(project, asset_type, entry["name"])
        registry.assets_by_key[key] = asset


# ── Tasks: schedule, status cascade replay, comments, previews, timesheets ──
def _resolve_entity(project: dict, task_entry: dict) -> dict:
    ref = task_entry["entity_ref"]
    entity_type = task_entry["entity_type"]

    if entity_type == "shot":
        return registry.shots_by_key[
            (project["id"], ref["episode"], ref["sequence"], ref["shot"])
        ]
    if entity_type == "sequence":
        return registry.sequences_by_key[(project["id"], ref["episode"], ref["sequence"])]
    if entity_type == "episode":
        return registry.episodes_by_key[(project["id"], ref["episode"])]
    if entity_type == "asset":
        return registry.assets_by_key[(project["id"], ref["asset_type"], ref["asset"])]

    raise RuntimeError(f"Unknown entity_type '{entity_type}' in tasks.json")


def _load_task(project: dict, task_entry: dict, c):
    entity = _resolve_entity(project, task_entry)
    for_entity = task_entry.get("for_entity") or FOR_ENTITY[task_entry["entity_type"]]
    task_type = ensure_task_type(task_entry["task_type"], for_entity)

    existing = gazu.task.get_task_by_entity(entity, task_type, client=c)
    if existing:
        return  # already loaded in a previous run against this DB — idempotent skip

    artist = registry.persons_by_email[task_entry["assignee_email"]]

    # new_task is kept over create_entity_tasks(entity, task_types) because it
    # takes assignees in the same call and we need the task record back to set
    # dates on it. If you ever want the whole pipeline stubbed out on an entity
    # in one request, swap in:
    #     gazu.task.create_entity_tasks(entity, task_types_for_this_entity)
    # and then assign/update each returned task.
    task = gazu.task.new_task(entity, task_type, assignees=[artist["id"]], client=c)
    task["start_date"] = task_entry["start_date"]
    task["real_start_date"] = task_entry["start_date"]
    task["due_date"] = task_entry["due_date"]
    task["created_at"] = task_entry["start_date"]
    task["updated_at"] = task_entry["due_date"]
    task["last_comment_date"] = task_entry["due_date"]
    task["estimation"] = task_entry["estimation_minutes"]
    gazu.task.update_task(task, client=c)

    for comment_entry in task_entry["comments"]:
        status = ensure_task_status(comment_entry["status"])
        comment = gazu.task.add_comment(
            task, status, comment_entry["text"],
            created_at=comment_entry["created_at"], client=c,
        )
        comment["updated_at"] = comment_entry["created_at"]
        gazu.task.update_comment(comment, client=c)

        # This is where thumbnails come from for shots, assets, sequences and
        # episodes alike: set_main_preview promotes the preview file to the
        # entity's thumbnail.
        preview_path = comment_entry.get("preview_path")
        if preview_path:
            preview_file = gazu.task.add_preview(task, comment, preview_path, client=c)
            if comment_entry.get("set_as_main_preview"):
                gazu.task.set_main_preview(preview_file, client=c)

    if task_entry.get("done_date"):
        gazu.task.update_task(
            {"id": task["id"], "done_date": task_entry["done_date"]}, client=c
        )

    for entry in task_entry["timesheets"]:
        gazu.task.set_time_spent(task, artist, entry["date"], entry["duration_minutes"], client=c)


def load_tasks(project: dict, tasks_data: list[dict]):
    with ThreadPoolExecutor(max_workers=WORKERS) as pool:
        futures = {
            pool.submit(_load_task, project, entry, client()): entry
            for entry in tasks_data
        }
        for i, future in enumerate(as_completed(futures), 1):
            entry = futures[future]
            try:
                future.result()
            except Exception as exc:
                ref = entry["entity_ref"]
                print(f"Task {ref} / {entry['task_type']} failed: {exc}")
            if i % 25 == 0 or i == len(tasks_data):
                print(f"  … {i}/{len(tasks_data)} tasks done")


# ── Budget ───────────────────────────────────────────────────────────────────
def load_budget(project: dict, project_data: dict, persons_data: list[dict]):
    budget_cfg = project_data["budget"]
    existing = [b for b in gazu.project.get_budgets(project) if b["name"] == budget_cfg["name"]]
    if existing:
        return existing[0]

    from datetime import datetime, timedelta
    start_date = datetime.strptime(project_data["start_date"], "%Y-%m-%d")

    budget = gazu.project.create_budget(
        project,
        budget_cfg["name"],
        budget_cfg["description"],
        budget_cfg["currency"],
        start_date,
        start_date + timedelta(days=budget_cfg["duration_days"]),
        budget_cfg["amount"],
    )

    for entry in persons_data:
        if entry["role"] == "admin" or not entry.get("department"):
            continue
        person = registry.persons_by_email[entry["email"]]
        department = ensure_department(entry["department"])
        gazu.client.post(
            f"data/projects/{project['id']}/budgets/{budget['id']}/entries",
            {
                "budget_id": budget["id"],
                "department_id": department["id"],
                "person_id": person["id"],
                "start_date": project_data["start_date"],
                "months_duration": str(budget_cfg["duration_days"] // 30),
                "daily_salary": entry["daily_salary"],
                "position": entry["position"],
                "seniority": "mid",
            },
        )
    return budget


# ── Folder orchestration ─────────────────────────────────────────────────────
def load_production_folder(folder: Path):
    def read(name):
        return json.loads((folder / f"{name}.json").read_text())

    project_data = read("project")
    print(f"Loading '{project_data['name']}' from {folder} …")

    load_persons(read("persons"))

    project = load_project(project_data)
    load_episodes(project, read("episodes"))
    load_sequences(project, read("sequences"))
    load_shots(project, read("shots"))
    load_assets(project, read("assets"))

    tasks_data = read("tasks")
    load_task_types(read("task_types"))
    load_task_statuses(tasks_data)

    print(f"Loading {len(tasks_data)} tasks on {WORKERS} threads…")
    load_tasks(project, tasks_data)

    print("Loading budget…")
    load_budget(project, project_data, read("persons"))

    print(f"Done with '{project_data['name']}'.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "data_dir", nargs="?", default=str(Path(__file__).parent / "data"),
        help="Directory containing one subfolder per production (default: ./data)",
    )
    args = parser.parse_args()

    gazu.set_host(HOST)
    gazu.log_in(LOGIN, PASSWORD)

    _build_avatar_pool()
    try:
        data_dir = Path(args.data_dir)
        folders = sorted(p for p in data_dir.iterdir() if p.is_dir() and (p / "project.json").exists())
        if not folders:
            print(f"No production folders found under {data_dir}")
            return
        for folder in folders:
            load_production_folder(folder)
    finally:
        _cleanup_avatar_pool()


if __name__ == "__main__":
    main()