---
paths:
  - "**/specs/**"
---

# OKF v0.3 for spec files

Every file under `specs/` except `specs/CLAUDE.md` follows the [Open Knowledge Format (OKF) v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/main/SPEC.md). `§` numbers below refer to that spec. These rules add to `specs/CLAUDE.md` and `specs.md`: the body still uses the `requirement.md` format from `specs/CLAUDE.md`; OKF adds the frontmatter and the bundle structure.

`specs/CLAUDE.md` has no frontmatter, so OKF treats it as a non-concept file (§3.2). Never add frontmatter to it.

## Bundle
- `specs/` is the bundle root (§2). Paths that start with `/` resolve from `specs/`, not from the repo root.
- `specs/index.md` holds the bundle metadata (§8.1) and lists every feature (§8):
  ```markdown
  ---
  okf_version: "0.3"
  title: Podcast on Console specs
  description: Requirements for Podcast on Console features and the app-wide contract. Use it to find what a feature must do.
  ---

  # Podcast on Console specs

  ## Contract

  * [App-wide contract](contract.md) - <description from its frontmatter>

  ## Features

  * [Feed subscription](feed-subscription/requirement.md) - <description from its frontmatter>
  ```
  When you add, rename or deprecate a spec, update its entry. Keep the existing frontmatter when you regenerate the file.
- `index.md` and `log.md` are reserved names at every level (§3.1): never use them for a spec. An `index.md` in a subdirectory and every `log.md` have no frontmatter (§8, §9).
- Files and directories whose names start with `.` are not part of the bundle (§3.2).

## Concepts: `requirement.md` and `contract.md`
Each one starts with frontmatter (§4):
```yaml
---
type: Requirement            # `Contract` for contract.md
title: Feed subscription
description: Subscribe to a podcast feed by URL.
status: draft                # draft | stable | deprecated
generated: { by: claude-code/claude-opus-5-5, at: "2026-12-12T10:00:00Z" }
---
```
- `type` is required: `Requirement` for a `requirement.md`, `Contract` for `contract.md`.
- Add `title` and `description` (one sentence; `index.md` reuses it).
- `status` is optional and defaults to `stable` (§5.4). If a spec is `draft` or `deprecated`, ask the user before implementing it.
- `generated` records who wrote the current content (§5.2). When you write or meaningfully change a spec, set `by` to your own actor (`<producer>/<version>`, e.g. `claude-code/<model-id>`) and `at` to now. A format, whitespace or link fix does not change `generated.at`.
- `verified` records a review. Only the user adds a `human:<id>` event. Never add one yourself, and never copy an old one forward after a meaningful change: a review older than `generated.at` no longer counts (§5.3).
- Add `stale_after` only when the user gives a review date (§5.5). Never invent one.
- Record outside material the spec is based on (an issue, a style guide, a standard) in `sources` with an `id`. Cite single claims with a footnote whose label is that `id` (§5.1): `...must accept RSS 2.0 feeds.[^rss-spec]`. Do not add a citations list to the body.

## Frontmatter syntax (§4)
- The file starts with a line that is exactly `---`; the block ends at the next exactly-`---` line. It must parse as a YAML 1.2 mapping.
- No duplicate keys, no custom YAML tags.
- Quote values that look like numbers, booleans or timestamps: `okf_version: "0.3"`, `at: "2026-12-12T10:00:00Z"`.
- Timestamps are RFC (Request for Comments) 3339: `"YYYY-MM-DDTHH:MM:SSZ"` (preferred) or `"YYYY-MM-DD"` (§5). A date-time without an offset is invalid.
- When editing, change only the keys you mean to change: keep unknown keys and do not reformat untouched values.
- Project-specific keys are named `x-poc-<name>` (§4.1).

## Body and links (§4.2, §6)
- The body is CommonMark plus GFM (GitHub Flavored Markdown) tables and `[^label]` footnotes only. Do not rely on other extensions.
- Link between specs with standard Markdown links, either relative (`../contract.md`) or bundle-rooted (`/contract.md`). Never use `[[wikilinks]]`.
- Paths are case-sensitive and percent-encoded if they contain spaces; kebab-case names avoid both.

## Fixtures
Fixtures are the sample files that tests read from a spec directory.
- Fixture `.md` files are not concepts: they have no frontmatter `type` (§3.2). Non-`.md` fixtures are assets.
- If a fixture must contain frontmatter with a `type` key (e.g. to test frontmatter handling), ask the user first: OKF would treat it as a concept.

## Renaming or retiring a spec (§5.4)
- Retire: keep the file, set `status: deprecated`.
- Rename or move: keep a short deprecated spec at the old path with `superseded_by: <path to the new spec>`, so links keep working.
- Optionally record the change in `specs/log.md` (§9): newest date first, `## YYYY-MM-DD` headings, one prose bullet per change.
