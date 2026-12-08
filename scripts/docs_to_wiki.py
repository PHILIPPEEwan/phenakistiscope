#!/usr/bin/env python3
"""Generate the GitHub wiki from the repository's Markdown documentation.

The wiki is a read-only copy: every page comes from a Markdown file of the
repository, and each run replaces the whole output directory (except `.git`).
Links between documents become wiki links, images are copied next to the pages,
other repository files are linked on GitHub, and a link to a missing file is an
error, so a broken link fails the run.

Usage: docs_to_wiki.py [--source DIR] [--repo OWNER/NAME] OUT_DIR
"""

from __future__ import annotations

import argparse
import os
import posixpath
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

BRANCH = "main"
ROOT_DOCS = ("README.md", "CONTRIBUTING.md", "CHANGELOG.md", "CODE_OF_CONDUCT.md")
DOCS_DIR = "docs"
HOME = f"{DOCS_DIR}/README.md"
# Sidebar sections, in order: the directory of a document picks its section.
SECTIONS = {
    ".": "Project",
    f"{DOCS_DIR}/user": "Guides",
    f"{DOCS_DIR}/extensions": "Guides",
    f"{DOCS_DIR}/technical": "Technical documentation",
    f"{DOCS_DIR}/adr": "Architecture decisions",
}

# An inline link or image: [text](target) or ![alt](target "title").
LINK = re.compile(r'(!?)(\[[^\]]*\]\()([^)\s]+)((?:\s+"[^"]*")?\))')
SCHEME = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")
FENCE = re.compile(r"^\s*(```|~~~)")


class BrokenLinkError(Exception):
    """A relative link points to a file that does not exist."""


@dataclass(frozen=True)
class Doc:
    path: str  # relative to the repository root, with forward slashes
    title: str
    page: str  # wiki page name


@dataclass
class Site:
    source: Path
    repo_url: str
    pages: dict[str, Doc]  # by path
    assets: set[str]  # repository paths of the images to copy

    def resolve(self, target: str, from_path: str, image: bool) -> str:
        """Return the wiki form of a link found in the document `from_path`."""
        if SCHEME.match(target) or target.startswith(("#", "/")):
            return target
        path, hash_, anchor = target.partition("#")
        resolved = posixpath.normpath(
            posixpath.join(posixpath.dirname(from_path), path)
        )
        file = self.source / resolved
        if resolved.startswith("..") or not file.exists():
            raise BrokenLinkError(f"{from_path}: {target}")
        if file.is_dir() and resolved != "." and (file / "README.md").is_file():
            resolved = posixpath.join(resolved, "README.md")
        if resolved in self.pages:
            return self.pages[resolved].page + hash_ + anchor
        if image:
            self.assets.add(resolved)
            return resolved
        kind = "tree" if file.is_dir() else "blob"
        return f"{self.repo_url}/{kind}/{BRANCH}/{resolved}{hash_}{anchor}"

    def render(self, doc: Doc) -> str:
        """Return the page for `doc`, with its links rewritten for the wiki."""
        lines = []
        in_code = False
        text = (self.source / doc.path).read_text(encoding="utf-8")
        for line in text.splitlines():
            if FENCE.match(line):
                in_code = not in_code
            elif not in_code:
                line = LINK.sub(
                    lambda m: (
                        m[1]
                        + m[2]
                        + self.resolve(m[3], doc.path, image=bool(m[1]))
                        + m[4]
                    ),
                    line,
                )
            lines.append(line)
        source = f"{self.repo_url}/blob/{BRANCH}/{doc.path}"
        lines += [
            "",
            "---",
            "",
            (
                f"*Generated from [`{doc.path}`]({source}). To change this page, "
                "edit that file in a pull request: edits made in the wiki are "
                "overwritten.*"
            ),
        ]
        return "\n".join(lines) + "\n"


def title_of(file: Path) -> str:
    for line in file.read_text(encoding="utf-8").splitlines():
        if line.startswith("# "):
            return line[2:].strip()
    return file.stem


def page_name(path: str, title: str) -> str:
    """Name a wiki page: `Home` for the docs index, otherwise the title up to
    its first colon (`ADR-0003: libmpv…` gives `ADR-0003`)."""
    if path == HOME:
        return "Home"
    return re.sub(r"[^\w.]+", "-", title.split(":", 1)[0]).strip("-")


def collect(source: Path) -> dict[str, Doc]:
    paths = [p for p in ROOT_DOCS if (source / p).is_file()]
    paths += sorted(
        p.relative_to(source).as_posix() for p in (source / DOCS_DIR).rglob("*.md")
    )
    docs = {}
    names = set()
    for path in paths:
        title = title_of(source / path)
        doc = Doc(path, title, page_name(path, title))
        if doc.page in names:
            sys.exit(f"two documents would become the wiki page {doc.page!r}")
        names.add(doc.page)
        docs[path] = doc
    return docs


def sidebar(docs: dict[str, Doc]) -> str:
    by_dir: dict[str, list[Doc]] = {}
    for doc in docs.values():
        if doc.path != HOME:
            by_dir.setdefault(posixpath.dirname(doc.path) or ".", []).append(doc)
    # Directories listed in SECTIONS come first, in its order.
    order = [*SECTIONS, *sorted(d for d in by_dir if d not in SECTIONS)]
    sections: dict[str, list[Doc]] = {}
    for directory in order:
        heading = SECTIONS.get(directory, directory)
        sections.setdefault(heading, []).extend(by_dir.get(directory, []))
    lines = ["**[Home](Home)**"]
    for name, members in sections.items():
        if members:
            lines += ["", f"**{name}**", ""]
            lines += [f"- [{doc.title}]({doc.page})" for doc in members]
    return "\n".join(lines) + "\n"


def repo_from_origin(source: Path) -> str:
    url = subprocess.run(
        ["git", "-C", str(source), "remote", "get-url", "origin"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    match = re.search(r"github\.com[:/](.+?)(?:\.git)?$", url)
    if not match:
        sys.exit(f"origin is not a GitHub repository: {url}; pass --repo")
    return match[1]


def clear(out: Path) -> None:
    """Empty `out`, keeping its `.git` so that it stays a clone of the wiki."""
    out.mkdir(parents=True, exist_ok=True)
    for entry in out.iterdir():
        if entry.name == ".git":
            continue
        if entry.is_dir():
            shutil.rmtree(entry)
        else:
            entry.unlink()


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Generate the GitHub wiki from the Markdown documentation."
    )
    parser.add_argument("out", type=Path, help="directory to write the wiki into")
    parser.add_argument(
        "--source",
        type=Path,
        default=Path(__file__).resolve().parent.parent,
        help="repository root to read (default: this script's repository)",
    )
    parser.add_argument(
        "--repo",
        default=os.environ.get("GITHUB_REPOSITORY"),
        help="OWNER/NAME on GitHub (default: $GITHUB_REPOSITORY, then origin)",
    )
    args = parser.parse_args()

    source = args.source.resolve()
    repo = args.repo or repo_from_origin(source)
    docs = collect(source)
    site = Site(source, f"https://github.com/{repo}", docs, set())
    try:
        rendered = {doc.page: site.render(doc) for doc in docs.values()}
    except BrokenLinkError as error:
        sys.exit(f"broken link in {error}")

    clear(args.out)
    for page, text in rendered.items():
        (args.out / f"{page}.md").write_text(text, encoding="utf-8")
    (args.out / "_Sidebar.md").write_text(sidebar(docs), encoding="utf-8")
    for asset in site.assets:
        (args.out / asset).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source / asset, args.out / asset)
    print(f"{len(rendered)} pages and {len(site.assets)} images written to {args.out}")


if __name__ == "__main__":
    main()
