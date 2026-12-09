# textstats

Tiny word statistics helpers.

- `textstats.wordfreq.tokenize(text)`: lower-cased words. A word is a run of
  ASCII letters, optionally joined by single inner apostrophes (`don't`,
  `rock'n'roll`). Leading and trailing apostrophes are not part of a word.
  Digits and other characters separate words.
- `textstats.wordfreq.top_words(text, n)`: the `n` most common words as
  `(word, count)` pairs, highest count first; equal counts are ordered
  alphabetically.
- `textstats.summary.summarize(text)`: one-line summary string.

Run the tests with `python3 -m unittest discover -s tests -t .`.
