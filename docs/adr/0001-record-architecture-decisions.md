# ADR-0001: Record architecture decisions as Markdown files in the repository

- **Status:** Accepted
- **Date:** 2026-11-19
- **Deciders:** Ewan, Alexandre

## Context

We make decisions that shape the whole product early: the language, the playback engine, the package format, how data is stored, how the phone remote talks to the app, how extensions are isolated. Months later, the reasons behind them are easy to forget.

The project brief asks for:

- a log of architecture decisions in the technical documentation, with for each one its context, the options, the choice and its consequences (part 03-C)
- documentation that lives in the repository, in Markdown (part 03-C)
- each of us being able to explain any choice at the defense (part 03-D)

ADR-0002, ADR-0003 and ADR-0007 were written before this one, during the first week. This ADR describes the format they already follow, so they don't need rewriting.

## Options considered

1. **One Markdown file per decision in `docs/adr/`**, numbered, in a fixed format
2. **A single `DECISIONS.md` file**, one section per decision
3. **GitHub issues or discussions**, one per decision
4. **The full MADR template**, copied as is

## Decision

We record each architecture decision as **one Markdown file in `docs/adr/`**, reviewed through a pull request like code.

### When to write an ADR

Write one when a decision:

- is hard or costly to reverse later, or
- shapes several parts of the product, or
- picks between several real options that the team discussed.

Examples: the language and toolkit, the playback engine, storage, network protocols, security mechanisms, the package format. Small implementation choices inside one module don't need one: a code comment or the pull request description is enough.

### File name and number

- The file is `docs/adr/NNNN-short-title.md`, with a four-digit number: `0004-sqlite-library-and-file-cache.md`.
- Numbers are never reused. A number can be reserved in an issue before the ADR is written, so numbers don't always follow the order of the dates (ADR-0007 was written before ADR-0004).
- Every ADR is listed in the decisions table of [`docs/README.md`](../README.md).

### Format

```markdown
# ADR-NNNN: <the decision, as a short sentence>

- **Status:** Proposed | Accepted | Superseded by ADR-NNNN
- **Date:** YYYY-MM-DD
- **Deciders:** the people who made the decision

## Context
## Options considered
## Decision
### Why
## Consequences
### Positive
### Negative
### Neutral
## Rejected options
```

| Section | What goes in it |
| --- | --- |
| Context | The problem, the constraints from the brief, and the facts that matter. Written so that someone outside the team understands it. |
| Options considered | A numbered list of the real options, including the chosen one. |
| Decision | The choice, stated precisely enough to check the code against it. **Why** gives the reasons, tied to the context. |
| Consequences | What the decision brings, what it costs, and what it requires from us later. Negative consequences are mandatory: every choice has some. |
| Rejected options | For each option not chosen, what it had going for it and why we didn't pick it. |

Extra sections are allowed when they help, such as *Spike results* or *Follow-ups* in ADR-0003.

### Status

| Status | Meaning |
| --- | --- |
| **Proposed** | Written and reviewed, but not final yet. The ADR says what will make it Accepted, for example a working prototype. |
| **Accepted** | Final. The code follows it. |
| **Superseded by ADR-NNNN** | Replaced by a later decision. The old ADR stays in the repository, with a link to the new one. |

### Review and changes

- Every ADR goes through a pull request reviewed by the other team member. Approving the pull request means agreeing with the decision. Disagreements are settled in the review, before merging.
- Once an ADR is Accepted, its content doesn't change, except for typos, broken links and its status. To change a decision, write a new ADR that supersedes the old one, and update the old one's status.

### Why

- **Files next to the code** are versioned with it, reviewed in the same pull requests, and readable without a GitHub account. Issues and discussions live outside the repository and get lost among the rest.
- **One file per decision** gives each decision its own history and its own review. In a single file, every new decision would edit the same file and conflict with the others.
- **A short fixed format** makes ADRs quick to write and to compare. The full MADR template has more sections than a two-person team needs.
- **The Rejected options section** is what we will be questioned on at the defense: "why not Qt?", "why not GStreamer?".

## Consequences

### Positive

- The reasons behind each choice are written down when they are fresh, and reviewed by both of us.
- Anyone joining the project can read the decisions in order and understand the architecture.
- Preparing the defense starts from documents that already exist.

### Negative

- Writing a good ADR takes an hour or two. We accept this for the few decisions that deserve one.
- An ADR can fall out of date if the code drifts from it without anyone writing a new ADR. Reviewers check that a pull request either follows the ADRs it touches or comes with a new one.

### Neutral

- The decisions table in `docs/README.md` must be updated by every pull request that adds an ADR or changes a status.

## Rejected options

### A single `DECISIONS.md` file

Easy to read top to bottom. We rejected it because every new decision edits the same file, so two decisions in progress conflict with each other, and one decision's history is mixed with all the others.

### GitHub issues or discussions

Comments make the debate visible, which is useful. We rejected them as the record itself because they live outside the repository and are not versioned with the code. The debate still happens in the ADR's pull request.

### The full MADR template

MADR is a well-known, more detailed ADR template, with sections such as decision drivers and pros and cons for every option. We kept its spirit but not all its sections, which would add work without helping a team of two.
