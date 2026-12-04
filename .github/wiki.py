#!/usr/bin/env python3
"""Turn docs/ into GitHub wiki pages: python3 wiki.py <docs-dir> <out-dir> <repo-url>."""
import os
import re
import sys

FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})")
CODE_SPAN = re.compile(r"(`+)(?:(?!\1)(?!\n[ \t]*\n).)+?\1", re.S)
LINK = re.compile(r'\]\(([^)\s]+)((?:\s+"[^"]*")?)\)')
UNSUPPORTED = re.compile(r"^ {0,3}\[[^\]]+\]:\s|\]\(<", re.M)
SCHEME = re.compile(r"^(?:[a-zA-Z][a-zA-Z0-9+.-]*:|//)")
FOOTNOTE = re.compile(r"\[\^[^\]\s]+\]")
ALERT = re.compile(r"^ {0,3}(?:>\s*)+\[!(?:NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*$", re.M | re.I)
HEADING = re.compile(r"^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$")
UNDERLINE = re.compile(r"^ {0,3}(=+|-+)\s*$")
STARTS_BLOCK = re.compile(r"^\s*(#{1,6}(\s|$)|\||>|[-*+]\s|\d+[.)]\s|=+\s*$|-+\s*$)")


def die(message):
    sys.exit(f"wiki.py: {message}")


def fenced(text):
    """Yield (line, in_code) for each line; a fence's own lines are code."""
    fence = None
    for line in text.splitlines(keepends=True):
        m = FENCE.match(line)
        if fence:
            yield line, True
            if m and m.group(1)[0] == fence[0] and len(m.group(1)) >= len(fence) and not line[m.end():].strip():
                fence = None
        elif m and not (m.group(1)[0] == "`" and "`" in line[m.end():]):
            fence = m.group(1)
            yield line, True
        else:
            yield line, False


def split_fences(text):
    """Yield (chunk, is_code) pairs so fenced blocks are never rewritten."""
    chunk, in_code = [], False
    for line, code in fenced(text):
        if chunk and code != in_code:
            yield "".join(chunk), in_code
            chunk = []
        chunk.append(line)
        in_code = code
    if chunk:
        yield "".join(chunk), in_code


def prose(text):
    """Yield (line number, line) for the lines outside fenced code."""
    for number, (line, code) in enumerate(fenced(text), 1):
        if not code:
            yield number, line.splitlines()[0]


def slug_text(text):
    """GitHub's slug of a heading's text, for text in ASCII."""
    text = text.lower()
    text = "".join(c for c in text if c.isalnum() or c in " -_")
    return text.replace(" ", "-")


def slug(heading):
    spans = []

    def keep(m):
        spans.append(m.group(2))
        return f"\0{len(spans) - 1}\0"

    text = re.sub(r"(`+)(.+?)\1", keep, heading)
    text = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"<[^>]+>", "", text)
    text = re.sub(r"(?<!\w)(_{1,2})(?=\S)(.+?)(?<=\S)\1(?!\w)", r"\2", text)
    text = re.sub(r"\0(\d+)\0", lambda m: spans[int(m.group(1))], text)
    return slug_text(text.strip())


def numbered(slugs):
    """Number repeats as github-slugger does: a made name that is taken counts on."""
    taken = {}
    for base in slugs:
        name = base
        while name in taken:
            taken[base] += 1
            name = f"{base}-{taken[base]}"
        taken[name] = 0
        yield name


def anchors(text):
    return set(numbered(slug(m.group(2)) for _, line in prose(text) if (m := HEADING.match(line))))


def check_headings(text, page):
    above, last = "", 0
    for number, line in prose(text):
        if number != last + 1:
            above = ""
        m = HEADING.match(line)
        if m and not m.group(2).isascii():
            die(f"{page}:{number}: a heading outside ASCII: its anchor cannot be checked")
        if UNDERLINE.match(line) and above.strip() and not STARTS_BLOCK.match(above):
            die(f"{page}:{number}: a line of = or - under text makes a heading: write a heading with #, or put a blank line before a rule")
        above, last = line, number


def is_image(chunk, end):
    """Whether the link text closed at chunk[end] opens with `![`."""
    depth = 0
    for i in range(end, -1, -1):
        depth += {"]": 1, "[": -1}.get(chunk[i], 0)
        if depth == 0:
            return i > 0 and chunk[i - 1] == "!"
    return False


def title_of(text, path):
    for chunk, is_code in split_fences(text):
        if is_code:
            continue
        for line in chunk.splitlines():
            if line.startswith("# "):
                return line[2:].strip()
    die(f"{path} has no H1 title")


def main():
    if len(sys.argv) != 4:
        die("usage: wiki.py <docs-dir> <out-dir> <repo-url>")
    docs, out, repo = os.path.realpath(sys.argv[1]), sys.argv[2], sys.argv[3].rstrip("/")
    root = os.path.dirname(docs)

    sources = sorted(
        os.path.join(d, f)
        for d, _, files in os.walk(docs)
        for f in files
        if f.endswith(".md")
    )
    if os.path.join(docs, "README.md") not in sources:
        die("docs/README.md, the index, is missing")
    names = {}
    heads = {}
    for path in sources:
        text = open(path, encoding="utf-8").read()
        check_headings(text, path)
        heads[path] = anchors(text)
        if path == os.path.join(docs, "README.md"):
            name = "Home"
        else:
            title = title_of(text, path)
            if not re.fullmatch(r"[A-Za-z0-9 _-]+", title):
                die(f"{path}: title {title!r} has a character the wiki link cannot carry")
            name = title.replace(" ", "-")
        if name.lower() in ("_sidebar", "_footer"):
            die(f"{path}: a page named {name} would be written over by the wiki's own page")
        if name.lower() in (n.lower() for n in names.values()):
            die(f"{path}: two pages are named {name}, ignoring case")
        names[path] = name

    def known_anchors(path):
        if path not in heads:
            heads[path] = anchors(open(path, encoding="utf-8").read())
        return heads[path]

    def convert(target, page, image):
        if SCHEME.match(target):
            return target
        rel, _, anchor = target.partition("#")
        if not rel:
            if anchor and anchor not in heads[page]:
                die(f"{page}: link to {target} names no heading of this page")
            return target
        resolved = os.path.normpath(os.path.join(os.path.dirname(page), rel))
        if not os.path.exists(resolved):
            die(f"{page}: link to {target} has no target")
        if os.path.commonpath([resolved, root]) != root:
            die(f"{page}: link to {target} leaves the repository")
        if anchor and resolved.endswith(".md") and anchor not in known_anchors(resolved):
            die(f"{page}: link to {target} names no heading of {os.path.relpath(resolved, root)}")
        suffix = "#" + anchor if anchor else ""
        if resolved in names:
            return names[resolved] + suffix
        kind = "raw" if image else "tree" if os.path.isdir(resolved) else "blob"
        return f"{repo}/{kind}/main/{os.path.relpath(resolved, root)}{suffix}"

    def rewrite(chunk, page):
        spans = []

        def mask(m):
            spans.append(m.group(0))
            return f"\0{len(spans) - 1}\0"

        chunk = CODE_SPAN.sub(mask, chunk)
        if FOOTNOTE.search(chunk):
            die(f"{page}: footnotes are not supported in a wiki")
        if ALERT.search(chunk):
            die(f"{page}: alert blocks are not supported in a wiki")
        if UNSUPPORTED.search(chunk):
            die(f"{page}: reference-style and angle-bracket links are not supported")
        chunk = LINK.sub(
            lambda m: f"]({convert(m.group(1), page, is_image(chunk, m.start()))}{m.group(2)})",
            chunk,
        )
        return re.sub(r"\0(\d+)\0", lambda m: spans[int(m.group(1))], chunk)

    os.makedirs(out, exist_ok=True)
    pages = {}
    for path, name in names.items():
        text = open(path, encoding="utf-8").read()
        pages[name] = "".join(
            chunk if is_code else rewrite(chunk, path)
            for chunk, is_code in split_fences(text)
        )
        with open(os.path.join(out, name + ".md"), "w", encoding="utf-8") as f:
            f.write(pages[name])

    sidebar = ["[Home](Home)"]
    for chunk, is_code in split_fences(pages["Home"]):
        for line in () if is_code else chunk.splitlines():
            if line.startswith("## "):
                sidebar += ["", f"**{line[3:].strip()}**", ""]
            elif line.startswith("- ["):
                m = re.match(r"- \[(?:[^\]`]|`[^`]*`)+\]\([^)\s]+\)", line)
                if not m:
                    die(f"docs/README.md: cannot make a sidebar entry from {line!r}")
                sidebar.append(m.group(0))
    with open(os.path.join(out, "_Sidebar.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(sidebar) + "\n")
    with open(os.path.join(out, "_Footer.md"), "w", encoding="utf-8") as f:
        f.write(
            f"This wiki is generated from [docs/]({repo}/tree/main/docs) on main. "
            "Edit the docs there, through a pull request.\n"
        )


main()
