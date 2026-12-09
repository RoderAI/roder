"""Text helpers for posts."""

import re


def word_count(text):
    """Number of whitespace-separated words."""
    return len(text.split())


def excerpt(text, words=30):
    """The first ``words`` words of ``text``, with an ellipsis if cut."""
    parts = text.split()
    if len(parts) <= words:
        return " ".join(parts)
    return " ".join(parts[:words]) + "..."


def slugify(title, max_length=None):
    slug = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")
    if max_length is None or len(slug) <= max_length:
        return slug
    if slug[max_length] == "-":
        return slug[:max_length]
    cut = slug[:max_length]
    if "-" in cut:
        return cut[: cut.rindex("-")]
    return cut
