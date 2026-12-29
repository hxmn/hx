#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.15"
# dependencies = ["plumbum>=1.9", "tree-sitter>=0.25", "tree-sitter-rust>=0.24"]
# ///
"""Checks the rules of docs/CONVENTIONS.md that need no judgement."""

import re
import sys
from collections import Counter
from pathlib import Path

import tree_sitter_rust
from plumbum import local
from tree_sitter import Language, Parser

REPOSITORY = Path(__file__).resolve().parent.parent
NAMED = {
    "const_item", "enum_item", "enum_variant", "field_declaration", "function_item",
    "function_signature_item", "mod_item", "static_item", "struct_item", "trait_item",
    "type_item",
}  # fmt: skip
VAGUE = {"util", "utils", "helpers", "common", "misc"}
PREFIXES = "is has as to into from with on try set".split()
SUFFIXES = "mut ref unchecked".split()
MAX_WORDS = 4
REASON = re.compile(r": (docs/(adrs|specs)/[\w.-]+\.md|https://\S+)$")
DOCUMENTS = {
    "adrs": "ADR", "backlog": "BACKLOG", "choices": "CHOICE", "plans": "PLAN",
    "scenarios": "SCENARIO", "specs": "SPEC",
}  # fmt: skip
ARCHIVES = {"done", "obsolete", "rejected"}
SCRIPT_HEAD = "#!/usr/bin/env -S uv run --script\n# /// script\n"


def name_words(name):
    if "_" not in name and name[:1].isupper() and not name.isupper():
        return re.findall(r"[A-Z][a-z0-9]*", name)
    words = [word for word in name.lower().split("_") if word]
    if len(words) > 1 and words[0] in PREFIXES:
        words = words[1:]
    if len(words) > 1 and words[-1] in SUFFIXES:
        words = words[:-1]
    return words


def preceding(node):
    """The attributes and comments directly above an item."""
    node = node.prev_sibling
    while node and node.type in ("attribute_item", "line_comment"):
        yield node.type, node.text.decode()
        node = node.prev_sibling


def item_problems(node):
    name = node.child_by_field_name("name")
    if node.type == "parameter":
        name = node.child_by_field_name("pattern")
        if name.type != "identifier":
            return
    elif node.type not in NAMED:
        return
    name = name.text.decode()
    above = list(preceding(node))
    is_test = any(kind == "attribute_item" and re.search(r"\btest\b(?!\))", text) for kind, text in above)
    if is_test:
        if name.startswith("test_"):
            yield 5, f"{name}: a test name has no test_ prefix"
        return
    words = name_words(name)
    if len(words) > MAX_WORDS:
        yield 2, f"{name}: {len(words)} words, at most {MAX_WORDS}"
    if node.type == "mod_item" and VAGUE & set(words):
        yield 4, f"{name}: not a word from the domain"
    owner = node.parent.parent
    inherits = owner and owner.type in ("trait_item", "enum_variant")
    is_public = any(child.type == "visibility_modifier" for child in node.children)
    if not (is_public or inherits or node.type in ("enum_variant", "parameter")):
        if any(text.startswith("///") for _, text in above):
            yield 7, f"{name}: a doc comment on an item that is not public"


def comment_problems(node):
    text = node.text.decode().strip()
    if node.type == "block_comment":
        yield 7, "a block comment"
    elif not text.startswith(("///", "//!", "// SAFETY:")):
        if not REASON.search(text):
            yield 7, "a comment without a link to its reason"


def rust_problems(file, parser):
    nodes = [parser.parse((REPOSITORY / file).read_bytes()).root_node]
    while nodes:
        node = nodes.pop()
        nodes.extend(node.children)
        found = comment_problems if node.type in ("line_comment", "block_comment") else item_problems
        for rule, problem in found(node):
            yield f"{file}:{node.start_point[0] + 1}", rule, problem


def document_problems(files):
    numbers = Counter()
    for file in files:
        parts = [part for part in Path(file).parts if part not in ARCHIVES]
        if parts[0] != "docs" or len(parts) < 3 or parts[1] not in DOCUMENTS:
            continue
        prefix = DOCUMENTS[parts[1]]
        if parts[1] == "backlog" and len(parts) == 4:
            prefix += "-" + parts[2].upper()
        if match := re.fullmatch(prefix + r"-(\d{4})-[a-z0-9-]+\.md", parts[-1]):
            numbers[prefix, match[1]] += 1
            if numbers[prefix, match[1]] > 1:
                yield file, 38, f"{prefix}-{match[1]} is used twice"
        elif parts[-1] != "README.md":
            yield file, 38, f"not named {prefix}-0000-summary.md"


def link_problems(file, text):
    for path in re.findall(r"docs/(?:adrs|specs)/(?:obsolete/)?[A-Z]+-\d{4}-[\w-]+\.md", text):
        if not (REPOSITORY / path).exists():
            yield file, 7, f"{path} does not exist"
    if file.endswith(".md"):
        for path in re.findall(r"\]\(([^)#:\s]+\.md)\)", text):
            if not (REPOSITORY / file).parent.joinpath(path).exists():
                yield file, 7, f"{path} does not exist"


def text_problems(file, text):
    yield from link_problems(file, text)
    if not file.endswith(".md") and re.search(r"(#|//).*\b(TODO|FIXME)\b", text):
        yield file, 37, "TODO and FIXME items go in the backlog"
    if file.startswith("scripts/") and not text.startswith(SCRIPT_HEAD):
        yield file, 29, "not a uv script with PEP 723 metadata"
    if file == "Makefile":
        phony = re.search(r"^\.PHONY:((?:.*\\\n)*.*)", text, re.M)[1].split()
        for target in re.findall(r"^([\w-]+):(?!=)", text, re.M):
            if target not in phony:
                yield file, 26, f"{target} is not .PHONY"


def main():
    with local.cwd(REPOSITORY):
        listed = local["git"]("ls-files", "--cached", "--others", "--exclude-standard")
    files = [file for file in listed.splitlines() if (REPOSITORY / file).is_file()]
    parser = Parser(Language(tree_sitter_rust.language()))
    problems = list(document_problems(files))
    for file in files:
        if file.endswith(".rs"):
            problems.extend(rust_problems(file, parser))
        if file.endswith((".rs", ".md", ".py", ".sh", ".toml", ".yml")) or file == "Makefile":
            if file != "scripts/check_conventions.py":
                problems.extend(text_problems(file, (REPOSITORY / file).read_text()))
    for place, rule, problem in problems:
        print(f"{place}: {problem} (rule {rule})")
    sys.exit(bool(problems))


if __name__ == "__main__":
    main()
