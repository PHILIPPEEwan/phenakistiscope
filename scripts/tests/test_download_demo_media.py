"""Tests for download_demo_media.py.

Run with `python3 -m unittest discover -s scripts/tests` (or pytest). The
downloads go to a local HTTP server started by the tests: no network needed.
"""

from __future__ import annotations

import contextlib
import hashlib
import io
import sys
import tempfile
import threading
import unittest
from collections.abc import Generator
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path, PurePosixPath
from typing import cast

# The script is not a package: its folder goes on the import path.
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import download_demo_media as demo

CONTENT = bytes(range(256)) * 4000  # About 1 MB, more than one chunk.
CONTENT_SHA256 = hashlib.sha256(CONTENT).hexdigest()


class FileServer(ThreadingHTTPServer):
    """Serves CONTENT at /film.mp4, with or without range support."""

    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), Handler)
        self.ranges = True
        self.failures_left = 0  # Requests to answer with a server error.
        self.requests: list[str | None] = []  # The Range header of each.

    def url(self, path: str = "/film.mp4") -> str:
        host, port = self.server_address[:2]
        return f"http://{host!s}:{port}{path}"


class Handler(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        server = cast(FileServer, self.server)
        server.requests.append(self.headers.get("Range"))
        if server.failures_left:
            server.failures_left -= 1
            self.send_error(503)
            return
        if self.path != "/film.mp4":
            self.send_error(404)
            return
        start = 0
        range_header = self.headers.get("Range")
        if server.ranges and range_header:
            start = int(range_header.removeprefix("bytes=").removesuffix("-"))
            if start >= len(CONTENT):
                self.send_error(416)
                return
            self.send_response(206)
        else:
            self.send_response(200)
        body = CONTENT[start:]
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, format: str, *args: object) -> None:
        pass


@contextlib.contextmanager
def file_server() -> Generator[FileServer]:
    server = FileServer()
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield server
    finally:
        server.shutdown()
        server.server_close()


def spec(url: str, sha256: str | None = CONTENT_SHA256) -> demo.FileSpec:
    return demo.FileSpec(url, PurePosixPath("film.mp4"), sha256, len(CONTENT))


class DownloadTest(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.target = self.folder / "Films" / "film.mp4"
        self.part = self.target.with_name("film.mp4.part")

    def test_downloads_and_checks_a_file(self) -> None:
        with file_server() as server:
            demo.download(spec(server.url()), self.target)
        self.assertEqual(self.target.read_bytes(), CONTENT)
        self.assertFalse(self.part.exists())

    def test_resumes_an_interrupted_download(self) -> None:
        self.part.parent.mkdir(parents=True)
        self.part.write_bytes(CONTENT[:1000])
        with file_server() as server:
            demo.download(spec(server.url()), self.target)
            self.assertEqual(server.requests, ["bytes=1000-"])
        self.assertEqual(self.target.read_bytes(), CONTENT)

    def test_starts_over_when_the_server_ignores_ranges(self) -> None:
        self.part.parent.mkdir(parents=True)
        self.part.write_bytes(b"stale bytes")
        with file_server() as server:
            server.ranges = False
            demo.download(spec(server.url()), self.target)
        self.assertEqual(self.target.read_bytes(), CONTENT)

    def test_finishes_a_part_file_that_is_already_complete(self) -> None:
        self.part.parent.mkdir(parents=True)
        self.part.write_bytes(CONTENT)
        with file_server() as server:
            demo.download(spec(server.url()), self.target)
        self.assertEqual(self.target.read_bytes(), CONTENT)

    def test_rejects_a_wrong_checksum_and_removes_the_file(self) -> None:
        with file_server() as server, self.assertRaises(demo.DownloadError):
            demo.download(spec(server.url(), sha256="0" * 64), self.target)
        self.assertFalse(self.target.exists())
        self.assertFalse(self.part.exists())

    def test_retries_server_errors(self) -> None:
        with file_server() as server:
            server.failures_left = 2
            demo.download(spec(server.url()), self.target, retry_delay=0)
            self.assertEqual(len(server.requests), 3)
        self.assertEqual(self.target.read_bytes(), CONTENT)

    def test_gives_up_after_the_last_attempt(self) -> None:
        with file_server() as server, self.assertRaises(demo.DownloadError):
            server.failures_left = 10
            demo.download(spec(server.url()), self.target, attempts=2, retry_delay=0)

    def test_does_not_retry_a_missing_file(self) -> None:
        with file_server() as server:
            with self.assertRaises(demo.DownloadError):
                demo.download(spec(server.url("/gone.mp4")), self.target)
            self.assertEqual(len(server.requests), 1)

    def test_knows_a_complete_file(self) -> None:
        self.target.parent.mkdir(parents=True)
        self.target.write_bytes(CONTENT)
        self.assertTrue(demo.is_complete(spec("https://unused"), self.target))
        self.target.write_bytes(CONTENT[:-1] + b"x")
        self.assertFalse(demo.is_complete(spec("https://unused"), self.target))


MANIFEST = """
schema = 1

[licenses."CC-BY-4.0"]
name = "Creative Commons Attribution 4.0 International"
url = "https://creativecommons.org/licenses/by/4.0/"

[[items]]
kind = "film"
title = "Spring (2019)"
author = "Blender Animation Studio"
license = "CC-BY-4.0"
source = "https://studio.blender.org/projects/spring/"
license_source = "https://archive.org/details/springopenmovie"
attribution = "Spring (2019) © Blender Animation Studio"
url = "https://example.org/spring.mp4"
save_as = "Films/spring.2019.mp4"

[[items.extras]]
url = "https://example.org/spring.en.srt"
save_as = "Films/spring.2019.en.srt"
"""


class ManifestTest(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def load(self, text: str) -> list[demo.Item]:
        path = self.folder / "manifest.toml"
        path.write_text(text, encoding="utf-8")
        return demo.load_manifest(path)

    def assert_rejected(self, text: str, message: str) -> None:
        with self.assertRaisesRegex(demo.ManifestError, message):
            self.load(text)

    def test_reads_items_and_their_extras(self) -> None:
        [item] = self.load(MANIFEST)
        self.assertEqual(item.kind, "film")
        self.assertEqual(item.license.id, "CC-BY-4.0")
        self.assertEqual(item.file.save_as, PurePosixPath("Films/spring.2019.mp4"))
        self.assertEqual(len(item.extras), 1)
        self.assertIsNone(item.file.sha256)

    def test_rejects_an_unknown_schema(self) -> None:
        self.assert_rejected(MANIFEST.replace("schema = 1", "schema = 2"), "schema")

    def test_rejects_an_unknown_license(self) -> None:
        self.assert_rejected(
            MANIFEST.replace('license = "CC-BY-4.0"', 'license = "CC0"'), "CC0"
        )

    def test_rejects_plain_http(self) -> None:
        self.assert_rejected(
            MANIFEST.replace("https://example.org/spring.mp4", "http://x/s.mp4"),
            "HTTPS",
        )

    def test_rejects_paths_outside_the_library(self) -> None:
        for path in ("../escape.mp4", "/etc/escape.mp4", "Films/../../escape.mp4"):
            with self.subTest(path=path):
                self.assert_rejected(
                    MANIFEST.replace("Films/spring.2019.mp4", path), "inside"
                )

    def test_rejects_a_file_saved_twice(self) -> None:
        self.assert_rejected(
            MANIFEST.replace("Films/spring.2019.en.srt", "Films/spring.2019.mp4"),
            "twice",
        )

    def test_rejects_a_malformed_checksum(self) -> None:
        self.assert_rejected(
            MANIFEST.replace(
                'save_as = "Films/spring.2019.mp4"',
                'save_as = "Films/spring.2019.mp4"\nsha256 = "ABC"',
            ),
            "sha256",
        )

    def test_rejects_a_missing_field(self) -> None:
        self.assert_rejected(
            MANIFEST.replace('author = "Blender Animation Studio"\n', ""), "author"
        )


class RealManifestTest(unittest.TestCase):
    """The manifest in the repository meets the brief, and can be verified."""

    def setUp(self) -> None:
        self.items = demo.load_manifest(demo.DEFAULT_MANIFEST)

    def count(self, kind: str) -> int:
        return sum(item.kind == kind for item in self.items)

    def test_has_enough_of_each_kind(self) -> None:
        self.assertGreaterEqual(self.count("film"), 5)
        self.assertGreaterEqual(self.count("episode"), 3)
        self.assertGreaterEqual(self.count("track"), 20)

    def test_every_file_has_a_checksum_and_a_size(self) -> None:
        for item in self.items:
            for file in item.files():
                with self.subTest(file=str(file.save_as)):
                    self.assertIsNotNone(file.sha256)
                    self.assertIsNotNone(file.size)

    def test_the_episodes_form_a_series(self) -> None:
        folders = {
            item.file.save_as.parent for item in self.items if item.kind == "episode"
        }
        self.assertEqual(len(folders), 1)


class LicenseTest(unittest.TestCase):
    def setUp(self) -> None:
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        path = self.folder / "manifest.toml"
        path.write_text(MANIFEST, encoding="utf-8")
        [self.item] = demo.load_manifest(path)

    def test_writes_the_license_next_to_the_file(self) -> None:
        path = demo.write_license(self.item, self.folder)
        self.assertEqual(path, self.folder / "Videos/Films/spring.2019.mp4.license.txt")
        text = path.read_text(encoding="utf-8")
        for expected in (
            "Spring (2019)",
            "Creative Commons Attribution 4.0 International (CC-BY-4.0)",
            "https://creativecommons.org/licenses/by/4.0/",
            "Attribution: Spring (2019) © Blender Animation Studio",
            "spring.2019.en.srt",
        ):
            self.assertIn(expected, text)

    def test_lists_every_item_in_the_credits(self) -> None:
        credits = demo.credits_text([self.item])
        self.assertIn("## Films", credits)
        self.assertNotIn("## Music", credits)
        self.assertIn("Spring (2019) © Blender Animation Studio", credits)


class CommandLineTest(unittest.TestCase):
    def test_lists_the_real_manifest(self) -> None:
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(demo.main(["--list", "--only", "series"]), 0)
        self.assertEqual(len(output.getvalue().splitlines()), 3)

    def test_reports_a_broken_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            broken = Path(folder) / "broken.toml"
            broken.write_text("schema = 1\n", encoding="utf-8")
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(demo.main(["--manifest", str(broken)]), 2)

    def test_rejects_unknown_groups(self) -> None:
        with (
            contextlib.redirect_stderr(io.StringIO()),
            self.assertRaises(SystemExit),
        ):
            demo.main(["--only", "films,podcasts"])


if __name__ == "__main__":
    unittest.main()
