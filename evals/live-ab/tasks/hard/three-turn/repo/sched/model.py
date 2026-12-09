"""Task model."""

from dataclasses import dataclass, field


@dataclass(frozen=True)
class Task:
    id: str
    duration: int
    priority: int = 0
    deps: tuple = field(default_factory=tuple)

    def __post_init__(self):
        if not self.id:
            raise ValueError("task id must not be empty")
        if self.duration < 0:
            raise ValueError(f"task {self.id}: negative duration")
        object.__setattr__(self, "deps", tuple(self.deps))
