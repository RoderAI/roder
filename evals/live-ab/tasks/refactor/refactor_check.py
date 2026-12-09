"""Structural check for the refactor task: the three modules import and use
shop.money.format_money and no longer define their own formatting helper."""

import ast
import pathlib

OLD_HELPERS = {"cart.py": "_fmt", "invoice.py": "format_cents", "report.py": "money"}


def check(workspace):
    shop = pathlib.Path(workspace) / "shop"
    problems = []
    money = shop / "money.py"
    if not money.is_file():
        return False, "shop/money.py missing"
    defs = {n.name for n in ast.walk(ast.parse(money.read_text())) if isinstance(n, ast.FunctionDef)}
    if "format_money" not in defs:
        problems.append("shop/money.py does not define format_money")
    for name, old in OLD_HELPERS.items():
        tree = ast.parse((shop / name).read_text())
        funcs = {n.name for n in ast.walk(tree) if isinstance(n, ast.FunctionDef)}
        if old in funcs:
            problems.append(f"shop/{name} still defines {old}")
        uses = any(
            (isinstance(n, ast.Name) and n.id == "format_money")
            or (isinstance(n, ast.Attribute) and n.attr == "format_money")
            for n in ast.walk(tree)
        )
        if not uses:
            problems.append(f"shop/{name} does not use format_money")
    return not problems, "; ".join(problems) or "structure ok"
