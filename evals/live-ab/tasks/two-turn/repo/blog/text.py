"""Text helpers for posts."""


def word_count(text):
    """Number of whitespace-separated words."""
    return len(text.split())


def excerpt(text, words=30):
    """The first ``words`` words of ``text``, with an ellipsis if cut."""
    parts = text.split()
    if len(parts) <= words:
        return " ".join(parts)
    return " ".join(parts[:words]) + "..."
