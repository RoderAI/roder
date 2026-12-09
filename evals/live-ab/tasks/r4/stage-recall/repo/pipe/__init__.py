"""Order pipeline: parse -> normalize -> dedupe -> join -> aggregate -> export.

The rules for every stage are in docs/PIPELINE.md.
"""

STAGES = ("parse", "normalize", "dedupe", "join", "aggregate", "export")
