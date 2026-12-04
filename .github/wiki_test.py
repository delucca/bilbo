#!/usr/bin/env python3
"""Self-test of wiki.py: python3 .github/wiki_test.py. One line a case; exit 1 when any fails."""
import os
import subprocess
import sys
import tempfile

CONVERTER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "wiki.py")
INDEX = "# Docs\n\n## Pages\n\n- [Extra](extra.md)\n"
OTHER = "# Other\n\n## Part\n"
BASE = {"README.md": INDEX, "other.md": OTHER}


def page(body):
    return {"extra.md": "# Extra\n\n" + body}


STOPS = [
    ("no-h1", {"extra.md": "Text.\n"}, "no H1"),
    ("title-character", {"extra.md": "# Bad: title\n"}, "title"),
    ("two-names", {"extra.md": "# OTHER\n"}, "two pages are named"),
    ("link-no-target", page("[x](nothere.md)\n"), "no target"),
    ("link-leaves-repo", page("[x](../../outside.txt)\n"), "leaves the repository"),
    ("reference-link", page("[a][b]\n\n[b]: https://example.com/\n"), "reference-style"),
    ("angle-link", page("[a](<foo bar.md>)\n"), "angle-bracket"),
    ("sidebar-line", {"README.md": INDEX + "- [broken entry\n", "extra.md": "# Extra\n"}, "sidebar entry"),
    ("footnote", page("A claim.[^1]\n\n[^1]: The note.\n"), "footnote"),
    ("alert", page("> [!NOTE]\n> A note.\n"), "alert"),
    ("anchor-of-another-page", page("[x](other.md#nothing)\n"), "names no heading of"),
    ("anchor-in-page", page("[x](#nothing)\n"), "names no heading of this page"),
    ("heading-outside-ascii", page("## Café\n"), "outside ASCII"),
    ("setext-dashes", page("Some text\n---\n"), "under text"),
    ("setext-equals", page("Some text\n=====\n"), "under text"),
    ("page-named-sidebar", {"extra.md": "# _Sidebar\n"}, "_Sidebar"),
    ("page-named-footer", {"extra.md": "# _Footer\n"}, "_Footer"),
    ("no-index", {"extra.md": "# Extra\n"}, "index, is missing"),
    ("lone-backticks", page("A lone ` tick.\n\n[x](nothere.md)\n\nAnother lone ` tick.\n"), "no target"),
    ("one-line-fence-is-a-span", page("```x```\n[^1]\n"), "footnote"),
]

PASSES = [
    ("baseline", page("Plain text and [other](other.md#part).\n")),
    ("footnote-in-fence", page("```text\n[^1]\n[^1]: a\n> [!NOTE]\n```\n")),
    ("footnote-in-span", page("A span `[^1]` and ``[^x] and `[^y]`` here.\n")),
    ("quote-no-alert", page("> A quote.\n\n> [!NOTES]\n> Not a type.\n\n> [!NOTE] text on the line.\n")),
    ("rule-under-list-and-table", page("- item\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |\n---\n")),
    ("rule-under-quote", page("> a quote\n---\n")),
    ("repeated-heading-numbered", page("## Echo\n\n## Echo\n\n[second](#echo-1)\n")),
    ("heading-with-code", page("## Read `_x_`\n\n[x](#read-_x_)\n")),
    ("span-over-a-line-end", page("A span `over two\n[gone](nothere.md) lines` of one paragraph.\n")),
    ("fence-shows-a-fence-line", page("```\n```text\n[^1]\n```\n")),
]


def run(files, index=True):
    with tempfile.TemporaryDirectory() as tmp:
        tmp = os.path.realpath(tmp)
        docs = os.path.join(tmp, "repo", "docs")
        os.makedirs(docs)
        with open(os.path.join(tmp, "outside.txt"), "w", encoding="utf-8") as f:
            f.write("x\n")
        merged = {**BASE, **files}
        if not index:
            del merged["README.md"]
        for name, text in merged.items():
            with open(os.path.join(docs, name), "w", encoding="utf-8") as f:
                f.write(text)
        done = subprocess.run(
            [sys.executable, "-I", "-B", CONVERTER, docs, os.path.join(tmp, "out"), "https://example.com/r"],
            capture_output=True,
            text=True,
        )
        return done.returncode, done.stderr.strip().replace(tmp, "<tmp>")


def main():
    failed = 0
    for name, files, needle in STOPS:
        code, line = run(files, index=name != "no-index")
        ok = code == 1 and line.startswith("wiki.py: ") and needle in line and "\n" not in line
        print(f"{name}: {'ok' if ok else 'FAILED'}: {line or 'exit ' + str(code)}")
        failed += not ok
    for name, files in PASSES:
        code, line = run(files)
        ok = code == 0 and not line
        print(f"{name}: {'ok' if ok else 'FAILED'}: {'exit 0' if ok else line}")
        failed += not ok
    sys.exit(1 if failed else 0)


main()
