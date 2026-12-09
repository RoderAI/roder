import unittest

from sched.model import Task
from sched.plan import plan


class PlanTest(unittest.TestCase):
    def test_chain(self):
        self.assertEqual(plan([Task("b", 1, deps=("a",)), Task("a", 1)]), ["a", "b"])


if __name__ == "__main__":
    unittest.main()
