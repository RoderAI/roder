"""Word frequency helpers. See README.md for the exact rules."""

import re
from collections import Counter

_WORD = re.compile(r"[a-z]+(?:'[a-z]+)*")


def tokenize(text):
    """Return the lower-cased words of ``text``."""
    return _WORD.findall(text.lower())


def top_words(text, n=3):
    """Return the ``n`` most common words as (word, count) pairs.

    Highest count first; equal counts are ordered alphabetically.
    """
    counts = Counter(tokenize(text))
    return sorted(counts.items(), key=lambda item: (-item[1], item[0]))[:n]
