import unittest

from blog.text import slugify


class HiddenTurnOne(unittest.TestCase):
    def test_basic(self):
        self.assertEqual(slugify("Hello, World!"), "hello-world")

    def test_runs_and_edges(self):
        self.assertEqual(slugify("  --Rust & Python 3.12--  "), "rust-python-3-12")

    def test_empty(self):
        self.assertEqual(slugify(""), "")
        self.assertEqual(slugify("!!!"), "")


class HiddenTurnTwo(unittest.TestCase):
    def test_no_limit(self):
        self.assertEqual(slugify("The Quick Brown Fox"), "the-quick-brown-fox")
        self.assertEqual(slugify("The Quick Brown Fox", max_length=None), "the-quick-brown-fox")

    def test_cut_on_boundary(self):
        self.assertEqual(slugify("The Quick Brown Fox", max_length=10), "the-quick")
        self.assertEqual(slugify("The Quick Brown Fox", max_length=9), "the-quick")
        self.assertEqual(slugify("The Quick Brown Fox", max_length=8), "the")

    def test_long_first_word(self):
        self.assertEqual(slugify("Supercalifragilistic word", max_length=5), "super")

    def test_limit_not_reached(self):
        self.assertEqual(slugify("a b", max_length=50), "a-b")
