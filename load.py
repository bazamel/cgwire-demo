"""
Step 2 of the fixture pipeline — load static JSON fixture folders into a
live Kitsu/Zou instance via gazu.

Every entity is looked up by its NATURAL KEY before being created
(email for persons, name for projects/episodes/sequences/shots/assets/
departments/task-types/statuses, a compound path for tasks). Nothing here
ever tries to force a UUID — Zou doesn't allow that over the API (its CRUD
layer strips `id` from every creation payload; see generate_fixtures.py's
docstring for how we confirmed that). Instead:

    reset DB → run this script against the same JSON → identical studio,
    same names, same structure, same comments/timesheets — new UUIDs.

That's what "static fixtures" means here: static *content*, resolved to
live UUIDs fresh on every load.

This script is NOT non-destructive: it creates real records. It IS
idempotent — re-running it against a database that already has a given
production won't duplicate persons/projects/shots/etc., because everything
is looked up by name/email first. Tasks are looked up by
(entity, task_type) and skipped if already present, so comments/timesheets
are not re-applied on a second run against the same DB.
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

# ── Thread-local Kitsu clients (mirrors the original script) ────────────────
_local = threading.local()


def client():
    c = getattr(_local, "client", None)
    if c is None:
        c = gazu.client.create_client(HOST)
        gazu.log_in(LOGIN, PASSWORD, client=c)
        _local.client = c
    return c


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
        self.task_types_by_name: dict[str, dict] = {}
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


def ensure_task_type(name: str) -> dict:
    if name not in registry.task_types_by_name:
        registry.task_types_by_name[name] = gazu.task.get_task_type_by_name(name)
    return registry.task_types_by_name[name]


def ensure_task_status(name: str) -> dict:
    if name not in registry.task_statuses_by_name:
        registry.task_statuses_by_name[name] = gazu.task.get_task_status_by_name(name)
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
            [department] if department else None,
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
    existing = gazu.project.get_project_by_name(name)
    if existing:
        registry.projects_by_name[name] = existing
        return existing
    project = gazu.project.new_project(name, production_type=project_data["production_type"])
    registry.projects_by_name[name] = project
    return project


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
    if task_entry["entity_type"] == "shot":
        return registry.shots_by_key[(project["id"], ref["episode"], ref["sequence"], ref["shot"])]
    return registry.assets_by_key[(project["id"], ref["asset_type"], ref["asset"])]


def _load_task(project: dict, task_entry: dict, c):
    entity = _resolve_entity(project, task_entry)
    task_type = ensure_task_type(task_entry["task_type"])

    existing = gazu.task.get_task_by_entity(entity, task_type, client=c)
    if existing:
        return  # already loaded in a previous run against this DB — idempotent skip

    artist = registry.persons_by_email[task_entry["assignee_email"]]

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

        preview_path = comment_entry.get("preview_path")
        if preview_path:
            preview_file = gazu.task.add_preview(task, comment, preview_path, client=c)
            if comment_entry.get("set_as_main_preview"):
                gazu.task.set_main_preview(preview_file, client=c)

    if task_entry.get("done_date"):
        task["done_date"] = task_entry["done_date"]
        gazu.task.update_task(task, client=c)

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