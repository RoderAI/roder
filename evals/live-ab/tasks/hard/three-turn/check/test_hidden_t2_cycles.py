import unittest

from sched.model import Task
from sched import plan as plan_mod


class HiddenT2Test(unittest.TestCase):
    def test_cycle(self):
        tasks = [Task("root", 1), Task("b", 1, deps=("a",)), Task("c", 1, deps=("b",)),
                 Task("a", 1, deps=("c", "root"))]
        with self.assertRaises(plan_mod.CycleError) as ctx:
            plan_mod.plan(tasks)
        self.assertEqual(ctx.exception.cycle, ["a", "c", "b", "a"])
        self.assertIsInstance(ctx.exception, ValueError)

    def test_self_cycle_and_smallest(self):
        tasks = [Task("m", 1, deps=("m",)), Task("k", 1, deps=("q",)), Task("q", 1, deps=("k",))]
        with self.assertRaises(plan_mod.CycleError) as ctx:
            plan_mod.plan(tasks)
        self.assertEqual(ctx.exception.cycle, ["k", "q", "k"])

    def test_critical_path(self):
        from sched.load import load_tasks
        total, ids = plan_mod.critical_path(load_tasks("examples/release.json"))
        self.assertEqual((total, ids), (43, ["fetch", "codegen", "compile", "package", "e2e", "publish"]))

    def test_critical_ties(self):
        tasks = [Task("b", 2), Task("a", 2), Task("c", 1, deps=("a", "b")), Task("d", 3)]
        self.assertEqual(plan_mod.critical_path(tasks), (3, ["a", "c"]))

    def test_critical_errors(self):
        with self.assertRaises(plan_mod.UnknownDependency):
            plan_mod.critical_path([Task("a", 1, deps=("x",))])
        with self.assertRaises(plan_mod.CycleError):
            plan_mod.critical_path([Task("a", 1, deps=("b",)), Task("b", 1, deps=("a",))])


if __name__ == "__main__":
    unittest.main()
