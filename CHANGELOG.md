# Changelog

All notable changes to Phenakistiscope are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). [CONTRIBUTING.md](CONTRIBUTING.md#versions-and-the-changelog) explains how a version is released.

## [Unreleased]

### Added

- Playback spike: the app plays a video fullscreen through libmpv, drawn into a GTK 4 window, with remote-style keys (#54).
- File-name recognition for films and episodes, tested against a set of hard cases (#53).
- CI pipeline: lint, tests and build on every pull request, described in `docs/technical/ci-cd.md`, with its badge in the README (#53).
- Architecture decisions: ADR-0002 (Rust and GTK 4), ADR-0003 (libmpv in a `GtkGLArea`) and ADR-0007 (Flatpak, proposed) (#25).
- Formatting, lint and commit-message checks with pre-commit, and Dependabot for dependency updates (#22).
- Repository setup: Rust workspace, GPL-3.0-or-later license, `.env.example` and `.gitignore`.

[Unreleased]: https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/commits/main
