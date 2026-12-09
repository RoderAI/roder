import unittest

from textstats.summary import summarize
from textstats.wordfreq import tokenize, top_words


class TokenizeTests(unittest.TestCase):
    def test_lowercases_and_splits(self):
        self.assertEqual(tokenize("Hello, World! hello"), ["hello", "world", "hello"])

    def test_keeps_inner_apostrophes(self):
        self.assertEqual(tokenize("Don't stop"), ["don't", "stop"])


class TopWordsTests(unittest.TestCase):
    def test_most_common_first(self):
        self.assertEqual(top_words("a b b c c c", 2), [("c", 3), ("b", 2)])

    def test_ties_are_alphabetical(self):
        self.assertEqual(top_words("pear apple pear apple fig", 2), [("apple", 2), ("pear", 2)])


class SummaryTests(unittest.TestCase):
    def test_summary_line(self):
        self.assertEqual(
            summarize("It's a cat. It's a dog."),
            "words=6 unique=4 top=a,it's,cat",
        )


if __name__ == "__main__":
    unittest.main()
