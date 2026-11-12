# CI/CD pipeline

The pipeline runs on GitHub Actions. It is defined in [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml).

## When it runs

| Event | What runs |
| --- | --- |
| A pull request is opened or updated, whatever its target branch | Every job |
| A commit lands on `main` (a merged pull request) | Every job |

A new push to a pull request cancels the run still in progress for that pull request, so only the latest commit is checked.

## Jobs

All three jobs run in parallel on `ubuntu-26.04`. Each job calls one `make` target, so you can run exactly the same command on your machine.

| Job | Command | What it checks |
| --- | --- | --- |
| `Lint` | `make lint` | Formatting (`cargo fmt --check`), then `cargo clippy` with every warning treated as an error |
| `Test` | `make test` | Every unit and integration test in the workspace |
| `Build` | `make build` | The release build of the whole workspace |

Before running its command, each job goes through the shared setup action, [`.github/actions/setup`](../../.github/actions/setup/action.yml):

1. Installs the system libraries the app links against: GTK 4 (`libgtk-4-dev`) and libmpv (`libmpv-dev`).
2. Installs the Rust toolchain pinned in [`rust-toolchain.toml`](../../rust-toolchain.toml), with `rustfmt` and `clippy`.
3. Restores the Cargo cache ([Swatinem/rust-cache](https://github.com/Swatinem/rust-cache)), so unchanged dependencies are not rebuilt.

Every Cargo command uses `--locked`: if `Cargo.lock` is out of date with the manifests, the job fails instead of silently resolving new versions.

## Merge rules

`Lint`, `Test` and `Build` are required checks on `main`: a pull request cannot be merged until all three pass, and it also needs one approving review. These rules are set by a repository admin (see issues #3 and #7).

## Reproducing a job locally

Install the same system libraries as CI:

```sh
# Fedora
sudo dnf install gtk4-devel mpv-devel
# Debian, Ubuntu
sudo apt install libgtk-4-dev libmpv-dev
```

Then run the job's command from the repository root: `make lint`, `make test` or `make build`. `make check` runs lint and tests together.

## Reading a failure

Open the pull request's **Checks** tab, select the red job, then the red step.

- **`make lint` fails on `cargo fmt`**: run `make fmt` and commit the result. The pre-commit hook does this for you if it is installed.
- **`make lint` fails on `cargo clippy`**: each error names the lint and links to its explanation. Fix the code; only silence a lint with `#[allow(...)]` and a written reason if the lint is wrong for that case.
- **`make test` fails**: the log shows the failing test and, for the file-name tests, the exact input that failed.
- **`--locked` error ("the lock file needs to be updated")**: run `cargo build` locally and commit the updated `Cargo.lock`.
- **The setup step fails on `apt-get`**: usually a temporary mirror outage. Re-run the job from the Checks tab.

## Secrets

The pipeline needs no secrets today, and tests must keep it that way: a test never calls an external API. Calls to TheMovieDB and MusicBrainz are replaced with mocks, so tests pass without a network connection or API keys.

When a job needs a secret, it is stored in the repository's **Settings → Secrets and variables → Actions** and read with `${{ secrets.NAME }}`. Secrets never go in the code, in the workflow files, or in `.env.example`.

## Continuous delivery

Building the Linux package on every merge to `main` is tracked in issue #15. The package format is decided in ADR-0007.
