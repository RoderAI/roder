# sched

Plans the order of build tasks with dependencies, priorities and durations.

Task files are JSON lists, see `examples/release.json`:

    [{"id": "compile", "duration": 12, "priority": 1, "deps": ["fetch"]}, ...]

`duration` is in minutes; `priority` defaults to 0 (higher runs first);
`deps` defaults to [].
