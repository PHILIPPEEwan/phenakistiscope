# Contributing to Phenakistiscope

This guide describes how a change goes from an idea to `main`. Following it keeps the history readable: anyone should be able to see who did what, when, and why.

Everything in the repository is written in English: code, comments, docs, issues, pull requests and commit messages.

By taking part, you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

Set up your machine as described in the README's [Development setup](README.md#development-setup) section. In short:

1. Install Rust with rustup, then GTK 4 and libmpv with their development files.
2. Install pre-commit, then run `pre-commit install` once in your clone.
3. Run `make check`. If it passes, your machine checks the same things as CI.

## The life of a change

```text
issue → branch → commits → pull request → review → merge → branch deleted
```

### 1. Start from an issue

Every change starts from an issue on the [project board](https://github.com/orgs/EpitechPGE3-2026/projects/603). If there is none, create one from a template: **Bug report**, **Feature** or **Task**.

Before starting, check that the issue has:

- an **assignee**: the person doing the work
- a **type label**: `feat`, `bug`, `docs`, `ci`, `a11y` or `chore`
- an **area label**: `library`, `playback`, `remote`, `extensions`, `ui` or `infra`
- a **milestone**: the Suivi it is due for

Then move it to **In Progress** on the board.

### 2. Create a branch

Branch from an up-to-date `main`:

```sh
git switch main
git pull
git switch -c feat/42-episode-numbers
```

Name the branch `<type>/<issue number>-<short-description>`, where the type is one of the commit types below. For example: `docs/41-contributing`, `fix/57-subtitle-offset`.

Keep branches short-lived, a few days at most. Split large work into several issues and pull requests.

### 3. Commit

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org). The `commit-msg` hook rejects any other format.

```text
<type>(<optional scope>): <what the commit does, in the imperative>
```

| Type | For |
| --- | --- |
| `feat` | A new feature |
| `fix` | A bug fix |
| `docs` | Documentation only |
| `test` | Adding or fixing tests |
| `refactor` | A code change that neither fixes a bug nor adds a feature |
| `perf` | A performance improvement |
| `ci` | The CI/CD pipeline |
| `build` | Dependencies and the build system |
| `chore` | Anything else: tooling, configuration |

The scope is the part of the product the commit touches, for example `library`, `playback`, `remote` or `adr`.

```text
feat(library): recognize 1x02 episode numbers
fix(playback): keep the overlay visible after seeking
docs(adr): ADR-0004 storage and cache
```

Commit with the email address linked to your GitHub account, so that GitHub shows the commits as yours. Keep each commit to one logical change that builds and passes the tests.

### 4. Check your work locally

```sh
make check
```

`make check` runs the same lint and tests as CI. The pre-commit hooks also run `cargo fmt` on every commit and `cargo clippy` on every push. The [CI/CD pipeline](docs/technical/ci-cd.md) page explains what each job checks and how to read a failure.

### 5. Open a pull request

Push your branch and open a pull request **against `main`**. The template asks for:

- `Closes #<issue>`, so that merging the pull request closes the issue. One pull request can close several issues.
- what the change does, and how to review it
- a checklist: tests, docs and accessibility

Give the pull request a Conventional Commits title, assign yourself, and request a review from the other team member. The board moves the issue to **In review** by itself.

To get early feedback on unfinished work, open the pull request as a **draft**.

### 6. Review

The other team member reviews every pull request. At the defense, each of us is questioned on any part of the code, so a review means understanding the change, not skimming it:

- Check out the branch and run it: `gh pr checkout <number>` (or `git switch <branch>`), then `make check`, then the app itself.
- Read the code, the tests and the docs.
- **Approve**, or **Request changes** with a comment that explains why.

The author answers every comment, with a fix or an explanation.

### 7. Merge

A pull request can be merged once:

- it has **one approving review**
- the `Lint`, `Test` and `Build` checks pass

The author then merges it with **Create a merge commit**. We don't squash or rebase: merge commits keep every commit and its author in the history, and they don't break branches built on top of the merged one.

Right after merging, click **Delete branch**.

### Pull requests that depend on each other

Avoid building a pull request on top of another one that isn't merged yet. If you have to:

1. Open the second pull request against the first one's branch, and say so at the top of its description.
2. Merge the first pull request, then **delete its branch**. GitHub then retargets the second pull request to `main`.
3. Before merging the second pull request, check that its base is `main`. If it isn't, merging lands the changes in the first branch instead of `main`.

## Dependency updates

Dependabot opens pull requests that update Cargo dependencies and GitHub Actions. Review them like any other pull request: read the changelog of the updated dependency, run `make check`, then approve and merge. They have no issue to close.

## Architecture decisions

A decision that is hard to reverse, or that shapes several parts of the product, gets an architecture decision record (ADR) in [`docs/adr/`](docs/adr/). [ADR-0001](docs/adr/0001-record-architecture-decisions.md) explains the format and when to write one.

## Versions and the changelog

We use [semantic versioning](https://semver.org), and tag a version at each milestone: `v0.1.0` for Suivi 1, `v0.2.0` for Suivi 2, and so on.

[`CHANGELOG.md`](CHANGELOG.md) follows [Keep a Changelog](https://keepachangelog.com). To release a version:

1. In a pull request, list every pull request merged since the last version under `Unreleased`, one line each.
2. In the same pull request, rename `Unreleased` to the new version with today's date, and add an empty `Unreleased` section above it.
3. Once that pull request is merged, tag the merge commit and push the tag:

   ```sh
   git switch main && git pull
   git tag -a v0.1.0 -m "v0.1.0"
   git push origin v0.1.0
   ```

## Using AI tools

AI tools are allowed, under the same rules as everything else:

- Declare the tools you use, and what for, in the README's *AI usage* section.
- Generated code goes through the same tests and review as any other code.
- You must be able to explain every line you commit.
- Generated images, icons and text must respect their licenses, and must not imitate an existing brand.

## Branch strategy

`main` is the only long-lived branch, and it always builds. It is protected: changes reach it only through a reviewed pull request whose checks pass, and nobody pushes to it directly. Every other branch lives only as long as its pull request.
