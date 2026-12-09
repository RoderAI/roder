"""Loads task lists from JSON files."""

import json

from sched.model import Task


def load_tasks(path):
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    ids = set()
    tasks = []
    for raw in doc:
        task = Task(id=raw["id"], duration=int(raw["duration"]), priority=int(raw.get("priority", 0)),
                    deps=tuple(raw.get("deps", ())))
        if task.id in ids:
            raise ValueError(f"duplicate task id {task.id!r}")
        ids.add(task.id)
        tasks.append(task)
    return tasks
