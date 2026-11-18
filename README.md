# Phenakistiscope

[![CI](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/EpitechPGE3-2026/G-PRO-500-PAR-5-1-professionalwork-49/actions/workflows/ci.yml)

A media center for the living room. It organises your films, series and music, plays them on the TV, and is controlled from your phone's browser, with nothing to install on the phone.

> **Status:** early development. Nothing here is ready for everyday use yet.

## Requirements

- Linux
- Rust, installed with [rustup](https://rustup.rs). The exact version is pinned in [`rust-toolchain.toml`](rust-toolchain.toml) and installed automatically the first time you run `cargo`.

## Build and run

```sh
cargo run -p phenakistiscope
```

## Tests

Run every test with one command:

```sh
make test
```

`make check` runs the linters and the tests, which is what CI checks on every pull request. See [CI/CD pipeline](docs/technical/ci-cd.md) for details.

## Development setup

Install [pre-commit](https://pre-commit.com) once, then enable the hooks in your clone:

```sh
uv tool install pre-commit   # or: pipx install pre-commit
pre-commit install
```

The hooks then run automatically:

| When | What |
| --- | --- |
| `git commit` | `cargo fmt`, whitespace and file checks, secret-key detection |
| Commit message | [Conventional Commits](https://www.conventionalcommits.org) format, for example `feat(library): parse episode numbers` |
| `git push` | `cargo clippy` with warnings treated as errors |

To run every check on all files: `pre-commit run --all-files`.

## Contributing

Every change goes through a pull request linked to an issue and reviewed by the other team member. Contribution guidelines will live in `CONTRIBUTING.md`.

## License

Phenakistiscope is free software, released under the GNU General Public License, version 3 or later. See [LICENSE](LICENSE).
