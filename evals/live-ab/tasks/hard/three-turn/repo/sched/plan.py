"""Task ordering."""


class UnknownDependency(ValueError):
    def __init__(self, task, dependency):
        super().__init__(f"{task} depends on unknown task {dependency}")
        self.task = task
        self.dependency = dependency


def plan(tasks):
    """Returns task ids in a valid execution order (see the README)."""
    raise NotImplementedError
