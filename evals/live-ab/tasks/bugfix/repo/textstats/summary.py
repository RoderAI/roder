"""One-line text summaries."""

from textstats.wordfreq import tokenize, top_words


def summarize(text, n=3):
    words = tokenize(text)
    top = ",".join(word for word, _ in top_words(text, n))
    return f"words={len(words)} unique={len(set(words))} top={top}"
