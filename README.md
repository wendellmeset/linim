# linim

Manage a project's open-source license in one command.

linim writes the root `LICENSE` file with the verbatim license text, records
the project's licensing decisions in a small committed `.linim` file, and
injects or updates SPDX-copyright headers at the top of every source file that
supports comments. Subfolders with their own `.linim` keep their own license
and headers, and a run from a parent directory respects them.

[![GitHub Downloads](https://img.shields.io/github/downloads/wendellmeset/linim/total?style=for-the-badge&logo=github&logoColor=white&label=TOTAL+DOWNLOADS&color=333333)](https://github.com/wendellmeset/linim/releases)
[![GitHub License](https://img.shields.io/github/license/wendellmeset/linim?style=for-the-badge&logo=github&logoColor=white&color=333333)](https://github.com/wendellmeset/linim/blob/main/LICENSE)
[![Latest Release](https://img.shields.io/github/v/release/wendellmeset/linim?style=for-the-badge&logo=github&logoColor=white&label=LATEST+RELEASE&color=333333)](https://github.com/wendellmeset/linim/releases/latest)

## Install

```sh
cargo build --release
# binary at target/release/linim
```

## Usage

```text
linim [OPTIONS] [PATH]
```

`PATH` defaults to the current directory.

| Option          | Meaning                                                            |
|-----------------|--------------------------------------------------------------------|
| `--new`         | Reconfigure from scratch, prompt for license and copyright, rewrite `LICENSE`, `.linim`, and every file's header. |
| `--no-headers`  | Write or update `LICENSE` only. Do not touch source file headers.  |
| `--license <SPDX>` | Pick the license by SPDX identifier instead of the interactive picker. Requires `--author`. |
| `--author <NAME>` | Copyright holder for non-interactive mode. Requires `--license`.  |
| `--year <YEAR>` | Copyright year for non-interactive mode. Defaults to the current year. Requires `--author`. |
| `--check`       | Verify headers without writing. Exit 1 on any missing, wrong, or ambiguous header. |
| `--verbose`     | Emit one line per updated file to stderr.                          |
| `-h, --help`    | Print help.                                                        |
| `-V, --version` | Print version.                                                     |

### Non-interactive mode

Pass `--license` and `--author` together to skip every prompt. Add `--year`
to pin the year; if omitted it defaults to the current calendar year. Combine
with `--new` to rewrite `LICENSE`, `.linim`, and all headers from scratch
without asking anything:

```sh
linim --new --license MIT --author "Jane Doe" --year 2026
linim --license Apache-2.0 --author "Jane Doe"   # year = current year
```

Flags are all-or-nothing: `--license` without `--author`, `--author` without
`--license`, or `--year` without both are rejected. The run is either fully
interactive (no flags) or fully non-interactive.

## How it works

On the first run linim:

1. If a recognized `LICENSE` already exists (an `SPDX-License-Identifier:`
   line, or a body matching a known license), it is used and the interactive
   license picker is skipped. Otherwise you pick a license.
2. You provide the copyright holder and year (prompted once).
3. linim writes `LICENSE` and `.linim`, then walks the tree and adds or updates
   the SPDX + copyright header at the top of every comment-capable source file.

On later runs, linim reuses `.linim` and makes no changes unless something
drifted: headers are compared against the expected form and only rewritten when
they differ, so repeated runs are effectively free.

Key properties:

- **Fast.** Skips hidden files and directories by default (including `.git`),
  and everything excluded by `.gitignore`, `.ignore`, `.git/info/exclude`, and
  your global gitignore. A whitelist rule (`!`) in any of those ignore files
  overrides the hidden skip: whitelisting a hidden file includes it, and
  whitelisting a hidden directory includes the directory and its contents
  (whitelisting only a file inside an otherwise hidden directory does not).
  Also skips files whose extension has no comment syntax; reads only the first
  8 KB of each file on the fast path. Correct files are never rewritten.
- **Safe.** Files with two or more qualifying headers are reported and left
  alone, never modified. Shebangs, encoding cookies, doctypes, and other
  preambles are preserved above the injected header.
- **Line-ending aware.** Injected headers use the file's existing line ending,
  so CRLF checkouts on Windows do not get mixed-ending diffs.
- **Deterministic.** Processing is parallel (rayon) but the report and
  per-file listing are in sorted path order.

## Check mode

`linim --check` is a read-only CI check. It reads `.linim` (and any nested
`.linim` under the path) for the expected license, holder, and year, walks the
same files as a normal run, and reports every file whose header is missing,
wrong, or ambiguous. It never writes `LICENSE`, `.linim`, or any source file,
and exits non-zero on any drift. Files governed by a nested `.linim` with
`headers = false` are left out of the check. `--license <SPDX>` can override
the expected identifier for the root scope only; `--author` and `--year` are
rejected with `--check`.

A `.linim` file is required; run linim once to create it.

## State file (`.linim`)

A small `key = value` file at the repo root, committed to git:

```text
# linim project state
spdx = MIT
holder = wendellmeset
year = 2026
headers = true
```

It stores only the project's licensing decisions. The truth is always derived
from the files themselves on each run, so broken or missing headers are caught
automatically and updates apply when the license, holder, or year changes.

## Subfolders with their own `.linim`

Running linim inside a subfolder works exactly as running it at a repo root:
the folder gets its own `.linim` and `LICENSE`, and only its subtree is
processed. Nothing is anchored to the git root.

When linim later runs in a parent directory, it respects every nested
`.linim`. Each `.linim` governs its own directory and everything below it, and
the nearest `.linim` wins. For each such subtree the parent run:

- writes or updates that folder's `LICENSE` from its `.linim`, just as a run
  inside that folder would;
- uses its `spdx`, `holder`, and `year` for every file header in the subtree;
- leaves the subtree's headers untouched when its `.linim` has
  `headers = false` (the folder's `LICENSE` is still synced);
- never rewrites the nested `.linim` itself.

Root flags (`--license`, `--author`, `--year`, `--new`) apply to the root
scope only. `--no-headers` suppresses header changes everywhere while still
syncing each scope's `LICENSE`. A malformed nested `.linim`, or one naming an
unknown SPDX identifier, fails the run before anything is written.

## Development

- `cargo test` to run the unit + integration tests.
- `cargo build --release` to build the production binary.
- `tools/gen-comment-map/` is a dev tool that regenerates the extension to comment-style table from `data/tokei_languages.json`. Not part of the build.
