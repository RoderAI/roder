import unittest

from sched.model import Task
from sched.plan import UnknownDependency, plan


class HiddenT1Test(unittest.TestCase):
    def test_priority_duration_id(self):
        tasks = [Task("c", 5), Task("b", 5), Task("a", 9), Task("z", 1, priority=-1), Task("p", 7, priority=3)]
        self.assertEqual(plan(tasks), ["p", "b", "c", "a", "z"])

    def test_dependencies_dominate(self):
        tasks = [Task("x", 1, priority=9, deps=("slow",)), Task("slow", 50), Task("mid", 5)]
        self.assertEqual(plan(tasks), ["mid", "slow", "x"])

    def test_release_example(self):
        from sched.load import load_tasks
        self.assertEqual(plan(load_tasks("examples/release.json")),
                         ["fetch", "lint", "docs", "codegen", "compile", "package", "unit", "e2e", "publish"])

    def test_unknown(self):
        with self.assertRaises(UnknownDependency) as ctx:
            plan([Task("a", 1, deps=("ghost",))])
        self.assertEqual((ctx.exception.task, ctx.exception.dependency), ("a", "ghost"))

    def test_empty(self):
        self.assertEqual(plan([]), [])


if __name__ == "__main__":
    unittest.main()
