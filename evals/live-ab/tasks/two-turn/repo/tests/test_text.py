import unittest

from blog.text import excerpt, word_count


class WordCountTests(unittest.TestCase):
    def test_counts_words(self):
        self.assertEqual(word_count("one  two\nthree"), 3)


class ExcerptTests(unittest.TestCase):
    def test_short_text_unchanged(self):
        self.assertEqual(excerpt("a b c", words=5), "a b c")

    def test_long_text_cut(self):
        self.assertEqual(excerpt("a b c d", words=2), "a b...")


if __name__ == "__main__":
    unittest.main()
