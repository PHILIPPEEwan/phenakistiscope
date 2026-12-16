#!/usr/bin/env python3
"""Download the demo media library, with each item's license next to it.

The list of media lives in a manifest (scripts/demo-media.toml by default):
where to download each file, where to save it, its checksum, and its license.
This script only reads it, so the library can change without touching code.

For each item, the script:
- downloads its files to a `.part` file, resuming an interrupted download
  where it stopped, and retrying network errors;
- checks the size and SHA-256 checksum, then moves the file in place;
- writes `<file>.license.txt` next to it: title, author, license, attribution
  and where it came from.
A file already in place with the right checksum is not downloaded again, so
the script can be run again to complete or repair the library. At the end, it
writes CREDITS.md at the top of the library, listing every item.

Videos go to DEST/Videos, music to DEST/Music.

Usage: download_demo_media.py [--manifest FILE] [--dest DIR]
                              [--only films,series,music] [--list] [--dry-run]

Only the Python standard library is needed (Python 3.11 or later).
"""

from __future__ import annotations

import argparse
import hashlib
import re
import shutil
import sys
import time
import tomllib
import urllib.error
import urllib.request
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from email.message import Message
from pathlib import Path, PurePosixPath
from types import TracebackType
from typing import Protocol, Self

MANIFEST_SCHEMA = 1
DEFAULT_MANIFEST = Path(__file__).with_name("demo-media.toml")
DEFAULT_DEST = Path("media")

# Where each kind of item goes, under the destination folder.
KIND_FOLDERS = {"film": "Videos", "episode": "Videos", "track": "Music"}
# The groups --only accepts, and the kinds in each.
GROUPS = {"films": {"film"}, "series": {"episode"}, "music": {"track"}}

USER_AGENT = "phenakistiscope-demo-media/1"
CHUNK_SIZE = 1 << 20
TIMEOUT_SECONDS = 60
ATTEMPTS = 4
# Room left free on the disk on top of what the downloads need.
DISK_MARGIN = 100 * (1 << 20)

SHA256_PATTERN = re.compile(r"^[0-9a-f]{64}$")


class ManifestError(Exception):
    """The manifest can't be used: the message says which entry and why."""


class DownloadError(Exception):
    """A file could not be downloaded, or isn't the expected file."""


@dataclass(frozen=True)
class License:
    id: str
    name: str
    url: str


@dataclass(frozen=True)
class FileSpec:
    url: str
    save_as: PurePosixPath  # relative to the kind's folder
    sha256: str | None
    size: int | None


@dataclass(frozen=True)
class Item:
    kind: str
    title: str
    author: str
    license: License
    source: str  # the work's own page
    license_source: str  # where the license was checked
    attribution: str
    file: FileSpec
    extras: tuple[FileSpec, ...]  # subtitles saved next to the file

    def files(self) -> tuple[FileSpec, ...]:
        return (self.file, *self.extras)

    def folder(self, dest: Path) -> Path:
        return dest / KIND_FOLDERS[self.kind]

    def license_path(self, dest: Path) -> Path:
        path = self.folder(dest) / self.file.save_as
        return path.with_name(path.name + ".license.txt")


# Reading the manifest


def load_manifest(path: Path, *, require_https: bool = True) -> list[Item]:
    """Reads and checks the whole manifest before anything is downloaded."""
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError) as error:
        raise ManifestError(f"{path}: {error}") from error
    if data.get("schema") != MANIFEST_SCHEMA:
        raise ManifestError(
            f"{path}: schema {data.get('schema')!r} is not {MANIFEST_SCHEMA}"
        )

    licenses = {
        license_id: License(
            license_id,
            _text(fields, "name", f"license {license_id}"),
            _url(fields, "url", f"license {license_id}", require_https),
        )
        for license_id, fields in _table(data, "licenses", "manifest").items()
    }

    items = []
    seen: set[PurePosixPath] = set()
    for index, fields in enumerate(data.get("items", []), start=1):
        where = f"item {index} ({fields.get('title', 'no title')})"
        kind = _text(fields, "kind", where)
        if kind not in KIND_FOLDERS:
            raise ManifestError(f"{where}: unknown kind {kind!r}")
        license_id = _text(fields, "license", where)
        if license_id not in licenses:
            raise ManifestError(f"{where}: license {license_id!r} is not listed")
        main = _file_spec(fields, where, require_https)
        extras = tuple(
            _file_spec(extra, f"{where}, extra file {number}", require_https)
            for number, extra in enumerate(fields.get("extras", []), start=1)
        )
        for spec in (main, *extras):
            target = PurePosixPath(KIND_FOLDERS[kind]) / spec.save_as
            if target in seen:
                raise ManifestError(f"{where}: {spec.save_as} is saved twice")
            seen.add(target)
        items.append(
            Item(
                kind=kind,
                title=_text(fields, "title", where),
                author=_text(fields, "author", where),
                license=licenses[license_id],
                source=_url(fields, "source", where, require_https),
                license_source=_url(fields, "license_source", where, require_https),
                attribution=_text(fields, "attribution", where),
                file=main,
                extras=extras,
            )
        )
    if not items:
        raise ManifestError(f"{path}: no items")
    return items


def _table(fields: dict, key: str, where: str) -> dict:
    value = fields.get(key)
    if not isinstance(value, dict) or not value:
        raise ManifestError(f"{where}: {key} must be a non-empty table")
    return value


def _text(fields: dict, key: str, where: str) -> str:
    value = fields.get(key)
    if not isinstance(value, str) or not value.strip():
        raise ManifestError(f"{where}: {key} must be a non-empty string")
    return value


def _url(fields: dict, key: str, where: str, require_https: bool) -> str:
    url = _text(fields, key, where)
    schemes = ("https://",) if require_https else ("https://", "http://")
    if not url.startswith(schemes):
        raise ManifestError(f"{where}: {key} must be an HTTPS URL, not {url!r}")
    return url


def _file_spec(fields: dict, where: str, require_https: bool) -> FileSpec:
    save_as = PurePosixPath(_text(fields, "save_as", where))
    if save_as.is_absolute() or ".." in save_as.parts or "\\" in str(save_as):
        raise ManifestError(f"{where}: save_as must stay inside its folder")
    sha256 = fields.get("sha256")
    if sha256 is not None and not (
        isinstance(sha256, str) and SHA256_PATTERN.match(sha256)
    ):
        raise ManifestError(f"{where}: sha256 must be 64 lowercase hex digits")
    size = fields.get("size")
    if size is not None and not (isinstance(size, int) and size > 0):
        raise ManifestError(f"{where}: size must be a positive integer")
    return FileSpec(_url(fields, "url", where, require_https), save_as, sha256, size)


# Downloading


class Response(Protocol):
    """What the download needs from an HTTP response."""

    status: int
    headers: Message

    def read(self, size: int = -1, /) -> bytes: ...

    def __enter__(self) -> Self: ...

    def __exit__(
        self,
        kind: type[BaseException] | None,
        error: BaseException | None,
        traceback: TracebackType | None,
        /,
    ) -> object: ...


Opener = Callable[[urllib.request.Request], Response]
Progress = Callable[[int, int | None], None]


def _open(request: urllib.request.Request) -> Response:
    return urllib.request.urlopen(request, timeout=TIMEOUT_SECONDS)


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        while chunk := file.read(CHUNK_SIZE):
            digest.update(chunk)
    return digest.hexdigest()


def is_complete(spec: FileSpec, target: Path) -> bool:
    """Whether `target` already holds the expected file."""
    if not target.is_file():
        return False
    if spec.size is not None and target.stat().st_size != spec.size:
        return False
    return spec.sha256 is None or sha256_of(target) == spec.sha256


def download(
    spec: FileSpec,
    target: Path,
    *,
    opener: Opener = _open,
    progress: Progress | None = None,
    attempts: int = ATTEMPTS,
    retry_delay: float = 2.0,
) -> None:
    """Downloads `spec` to `target`, through `target.part`, and checks it.

    An existing `.part` file is resumed with an HTTP range request; a server
    that ignores the range sends the whole file again, which replaces it.
    Network errors are retried, waiting longer each time.
    """
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(target.name + ".part")
    for attempt in range(1, attempts + 1):
        try:
            _fetch(spec.url, part, opener, progress)
            break
        except (urllib.error.URLError, TimeoutError, ConnectionError) as error:
            if isinstance(error, urllib.error.HTTPError) and error.code < 500:
                raise DownloadError(f"{spec.url}: HTTP {error.code}") from error
            if attempt == attempts:
                raise DownloadError(f"{spec.url}: {error}") from error
            time.sleep(retry_delay * attempt)

    size = part.stat().st_size
    if spec.size is not None and size != spec.size:
        part.unlink()
        raise DownloadError(f"{spec.url}: got {size} bytes, expected {spec.size}")
    if spec.sha256 is not None:
        actual = sha256_of(part)
        if actual != spec.sha256:
            part.unlink()
            raise DownloadError(
                f"{spec.url}: checksum {actual} does not match the manifest's"
                f" {spec.sha256}"
            )
    part.replace(target)


def _fetch(url: str, part: Path, opener: Opener, progress: Progress | None) -> None:
    offset = part.stat().st_size if part.exists() else 0
    headers = {"User-Agent": USER_AGENT}
    if offset:
        headers["Range"] = f"bytes={offset}-"
    try:
        response = opener(urllib.request.Request(url, headers=headers))
    except urllib.error.HTTPError as error:
        # 416: the range starts at the end, so the part file is complete.
        if error.code == 416 and offset:
            return
        raise
    with response:
        if response.status != 206:
            offset = 0  # The server sends the whole file.
        length = response.headers.get("Content-Length")
        total = offset + int(length) if length and length.isdigit() else None
        with part.open("ab" if offset else "wb") as file:
            done = offset
            while chunk := response.read(CHUNK_SIZE):
                file.write(chunk)
                done += len(chunk)
                if progress:
                    progress(done, total)


# License files


def license_text(item: Item) -> str:
    files = "\n".join(f"  {spec.save_as.name}" for spec in item.files())
    return f"""\
{item.title}
by {item.author}

License: {item.license.name} ({item.license.id})
License text: {item.license.url}

Attribution: {item.attribution}

Source: {item.source}
License checked at: {item.license_source}
Downloaded from: {item.file.url}

Files under this license:
{files}
"""


def write_license(item: Item, dest: Path) -> Path:
    path = item.license_path(dest)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(license_text(item), encoding="utf-8")
    return path


def credits_text(items: Iterable[Item]) -> str:
    lines = [
        "# Demo library credits",
        "",
        "Every work in this library is free to share under the license given.",
        "Each file has its full license notice next to it, in `<file>.license.txt`.",
        "",
    ]
    for heading, kinds in (
        ("Films", {"film"}),
        ("Series", {"episode"}),
        ("Music", {"track"}),
    ):
        chosen = [item for item in items if item.kind in kinds]
        if not chosen:
            continue
        lines += [f"## {heading}", ""]
        lines += [
            f"- {item.attribution} [{item.license.id}]({item.license.url})"
            for item in chosen
        ]
        lines.append("")
    return "\n".join(lines)


# Command line


def parse_arguments(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Download the demo media library, with each item's license."
    )
    parser.add_argument(
        "--manifest",
        type=Path,
        default=DEFAULT_MANIFEST,
        help="the list of media (default: %(default)s)",
    )
    parser.add_argument(
        "--dest",
        type=Path,
        default=DEFAULT_DEST,
        help="where to save the library: videos go to DEST/Videos, music to"
        " DEST/Music (default: %(default)s)",
    )
    parser.add_argument(
        "--only",
        type=_groups,
        default=set(GROUPS),
        help="download only these groups, separated by commas: " + ", ".join(GROUPS),
    )
    parser.add_argument(
        "--list", action="store_true", help="list the items and their licenses"
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="say what would be downloaded, without downloading",
    )
    return parser.parse_args(argv)


def _groups(text: str) -> set[str]:
    groups = {group.strip() for group in text.split(",") if group.strip()}
    unknown = groups - set(GROUPS)
    if unknown or not groups:
        raise argparse.ArgumentTypeError(
            f"choose among {', '.join(GROUPS)}, not {text!r}"
        )
    return groups


def plural(count: int, noun: str) -> str:
    return f"{count} {noun}" if count == 1 else f"{count} {noun}s"


def human_size(size: int | None) -> str:
    if size is None:
        return "unknown size"
    value = float(size)
    for unit in ("B", "KB", "MB"):
        if value < 1000:
            return f"{value:.0f} {unit}"
        value /= 1000
    return f"{value:.1f} GB"


def _progress_printer(label: str) -> Progress:
    last = [0.0]

    def show(done: int, total: int | None) -> None:
        now = time.monotonic()
        if now - last[0] < 0.5 and done != total:
            return
        last[0] = now
        share = f"{done * 100 // total:3d} %" if total else human_size(done)
        print(f"\r  {label}: {share}", end="", file=sys.stderr, flush=True)

    return show


def main(argv: list[str] | None = None) -> int:
    arguments = parse_arguments(sys.argv[1:] if argv is None else argv)
    try:
        items = load_manifest(arguments.manifest)
    except ManifestError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    kinds = set().union(*(GROUPS[group] for group in arguments.only))
    items = [item for item in items if item.kind in kinds]

    if arguments.list:
        for item in items:
            print(f"{item.kind:8} {item.title} — {item.author} [{item.license.id}]")
        return 0

    dest: Path = arguments.dest
    pending = [
        (item, spec, item.folder(dest) / spec.save_as)
        for item in items
        for spec in item.files()
        if not is_complete(spec, item.folder(dest) / spec.save_as)
    ]
    needed = sum(spec.size or 0 for _, spec, _ in pending)
    print(
        f"{plural(len(items), 'item')}; {plural(len(pending), 'file')} to download"
        f" ({human_size(needed)}) into {dest}/",
        file=sys.stderr,
    )
    if arguments.dry_run:
        for _, spec, target in pending:
            print(f"  {target}  <-  {spec.url}")
        return 0

    dest.mkdir(parents=True, exist_ok=True)
    free = shutil.disk_usage(dest).free
    if needed + DISK_MARGIN > free:
        print(
            f"error: {human_size(needed)} to download, but only"
            f" {human_size(free)} free in {dest}",
            file=sys.stderr,
        )
        return 1

    failed: set[Item] = set()
    for number, (item, spec, target) in enumerate(pending, start=1):
        label = f"[{number}/{len(pending)}] {spec.save_as.name}"
        try:
            download(spec, target, progress=_progress_printer(label))
            print(f"\r  {label}: done", file=sys.stderr)
        except (DownloadError, OSError) as error:
            print(f"\r  {label}: FAILED: {error}", file=sys.stderr)
            failed.add(item)
        if spec.sha256 is None:
            print(f"  warning: no checksum for {spec.url}", file=sys.stderr)

    complete = [item for item in items if item not in failed]
    for item in complete:
        write_license(item, dest)
    if complete:
        (dest / "CREDITS.md").write_text(credits_text(complete), encoding="utf-8")

    if failed:
        print(
            f"{plural(len(failed), 'item')} failed: run the script again to retry.",
            file=sys.stderr,
        )
        return 1
    print(f"The demo library is ready in {dest}/", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
