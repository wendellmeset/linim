// SPDX-FileCopyrightText: 2026 wendellmeset
// SPDX-License-Identifier: GPL-3.0-or-later

//! The top-level pipeline: turn parsed arguments into a finished run.
//!
//! Returns `true` if any file hit an error during processing (so `main.rs` can
//! set the exit code); `false` otherwise. No argument parsing, no error
//! printing, no `process::exit`; those belong to `main.rs`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::cli::args::Args;
use crate::copyright;
use crate::error::{LinimError, Result};
use crate::helpers;
use crate::license::{picker, registry};
use crate::process::parallel;
use crate::process::single::{Context, Mode};
use crate::process::summary;
use crate::scope::Scopes;
use crate::state::{self, State};
use crate::walker;

/// Resolve the license and copyright for this run.
///
/// Precedence, from strongest to weakest:
///
/// - non-interactive flags (`--license` + `--author`, optional `--year`):
///   use them as given and never prompt; an omitted year is the current
///   calendar year. `--new` adds nothing here, since these flags already
///   bypass `.linim` and any existing `LICENSE`.
/// - `--new`: ignore `.linim` and any `LICENSE`; use the interactive picker
///   and always prompt for copyright.
/// - existing `.linim`: reuse both the stored license and copyright.
/// - detected `LICENSE`: use its SPDX identifier, then prompt for copyright.
/// - otherwise: the interactive picker, then prompt for copyright.
fn resolve(
    args: &Args,
    existing: Option<&State>,
) -> Result<(&'static registry::LicenseEntry, copyright::CopyrightInfo)> {
    if let (Some(spdx), Some(author)) = (args.license.as_deref(), args.author.as_deref()) {
        let entry = registry::by_spdx(spdx)?;
        let info = copyright::from_flags(author, args.year);
        return Ok((entry, info));
    }

    if args.new {
        let entry = picker::pick()?;
        let info = copyright::resolve(None)?;
        return Ok((entry, info));
    }

    if let Some(state) = existing {
        let entry = registry::by_spdx(&state.spdx)?;
        let info = copyright::resolve(Some(state))?;
        return Ok((entry, info));
    }

    let entry = match crate::license::detect::detect(&args.path)? {
        Some(spdx) => registry::by_spdx(&spdx)?,
        None => picker::pick()?,
    };
    let info = copyright::resolve(None)?;
    Ok((entry, info))
}

/// Run the full pipeline. `Ok(true)` means the run should exit non-zero:
/// a file failed, or `--check` found drift. `Ok(false)` means a clean run
/// (with or without changes).
pub fn run(args: Args) -> Result<bool> {
    // Phase 1: fail fast if the path is unusable.
    if !args.path.is_dir() {
        return Err(LinimError::io(
            &args.path,
            io::Error::new(io::ErrorKind::NotFound, "path is not a directory"),
        ));
    }

    // `--check` is a separate, read-only pipeline: it never resolves
    // interactively, never writes LICENSE/.linim, and never rewrites headers.
    if args.check {
        return check(&args);
    }

    // Phase 2: read the existing `.linim`, if any.
    let existing_state = state::read(&args.path)?;

    // Phase 3: resolve license and copyright (reuse or reconfigure).
    let (entry, info) = resolve(&args, existing_state.as_ref())?;

    // Phase 4: build the new state.
    let mut new_state = State::new(entry.spdx.to_string(), info.holder.clone(), info.year);
    new_state.headers_enabled = !args.no_headers;

    // Phase 5: find nested `.linim` scopes and validate them before any writes.
    // The root run respects each nested state: that subtree gets the license,
    // holder, year, and header policy stored in its own `.linim`.
    let nested_dirs = walker::collect_state_dirs(&args.path)?;
    let scopes = Scopes::load(&args.path, new_state.clone(), &nested_dirs, Mode::Write)?;

    // Phase 6: write `LICENSE` in the root and in every nested scope if it
    // differs (byte-exact after trailing newlines; legal text is not
    // whitespace-normalized away).
    for scope in scopes.iter() {
        sync_license(&scope.dir, &scope.license_text())?;
    }

    // Phase 7: write the root `.linim` only if the state changed. Nested
    // `.linim` files are read-only inputs: they are never rewritten here.
    if existing_state.as_ref() != Some(&new_state) {
        state::write(&args.path, &new_state)?;
    }

    // Phase 8: `--no-headers` stops here, after the LICENSE/.linim writes.
    if args.no_headers {
        return Ok(false);
    }

    // Phase 9-10: walk and process, using the nearest scope's context for each
    // file. Files governed by a scope with `headers = false` are left alone.
    let all_paths = walker::collect_files(&args.path)?;
    let (paths, contexts) = scoped_paths(all_paths, &scopes);
    let results = parallel::process_all_with(&paths, &contexts);
    let summary = summary::summarize(&results, &paths, args.verbose, Mode::Write);

    // Phase 11: report and report failure.
    if summary.verbose {
        eprint!("{}", summary.render_verbose(&args.path));
    }
    print!("{}", summary.render(&args.path));
    Ok(summary.has_failures())
}

/// Write `LICENSE` under `dir` when it differs from `license_text`,
/// tolerating only trailing-newline differences.
fn sync_license(dir: &Path, license_text: &str) -> Result<()> {
    let license_path = dir.join("LICENSE");
    let needs_write = match fs::read_to_string(&license_path) {
        Ok(existing) => {
            helpers::trim_trailing_newlines(&existing)
                != helpers::trim_trailing_newlines(license_text)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(e) => return Err(LinimError::io(&license_path, e)),
    };
    if needs_write {
        fs::write(&license_path, license_text)
            .map_err(|e| LinimError::io(&license_path, e))?;
    }
    Ok(())
}

/// Pair each walked file with the context of the scope that governs it,
/// dropping files whose scope has headers disabled.
fn scoped_paths<'a>(
    all_paths: Vec<PathBuf>,
    scopes: &'a Scopes,
) -> (Vec<PathBuf>, Vec<&'a Context>) {
    let mut paths = Vec::with_capacity(all_paths.len());
    let mut contexts = Vec::with_capacity(all_paths.len());
    for path in all_paths {
        if let Some(ctx) = scopes.context_for(&path) {
            paths.push(path);
            contexts.push(ctx);
        }
    }
    (paths, contexts)
}

/// Run the read-only header check behind `--check`.
///
/// Requires an existing `.linim`: the expected SPDX expression, holder, and
/// year are the project's committed decisions. `--license` may override the
/// expected SPDX for CI. Nothing is prompted and nothing is written; the check
/// path stops before every rewrite rather than writing and diffing afterwards.
fn check(args: &Args) -> Result<bool> {
    let project = state::read(&args.path)?.ok_or(LinimError::StateFileMissing)?;
    let spdx = args.license.as_deref().unwrap_or(&project.spdx);
    let entry = registry::by_spdx(spdx)?;

    // `--license` overrides the root scope only; nested `.linim` states keep
    // their own expected license. Root check always inspects headers, even
    // when the root state recorded `headers = false`.
    let mut root_state = project;
    root_state.spdx = entry.spdx.to_string();
    root_state.headers_enabled = true;

    let nested_dirs = walker::collect_state_dirs(&args.path)?;
    let scopes = Scopes::load(&args.path, root_state, &nested_dirs, Mode::Check)?;

    let all_paths = walker::collect_files(&args.path)?;
    let (paths, contexts) = scoped_paths(all_paths, &scopes);
    let results = parallel::process_all_with(&paths, &contexts);
    let summary = summary::summarize(&results, &paths, args.verbose, Mode::Check);
    print!("{}", summary.render(&args.path));
    Ok(summary.has_failures())
}
