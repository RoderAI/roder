import unittest

from textstats.summary import summarize
from textstats.wordfreq import tokenize, top_words


class HiddenBugfix(unittest.TestCase):
    def test_outer_apostrophes_dropped(self):
        self.assertEqual(tokenize("'quoted' it's"), ["quoted", "it's"])

    def test_multi_apostrophe_word(self):
        self.assertEqual(tokenize("Rock'n'Roll forever"), ["rock'n'roll", "forever"])

    def test_digits_separate_words(self):
        self.assertEqual(tokenize("abc123def"), ["abc", "def"])

    def test_tie_order_with_large_n(self):
        self.assertEqual(
            top_words("z y x z y x w", 10),
            [("x", 2), ("y", 2), ("z", 2), ("w", 1)],
        )

    def test_empty(self):
        self.assertEqual(top_words("", 3), [])
        self.assertEqual(summarize(""), "words=0 unique=0 top=")
