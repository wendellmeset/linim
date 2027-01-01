// SPDX-FileCopyrightText: 2026 wendellmeset
// SPDX-License-Identifier: GPL-3.0-or-later

//! Directory traversal: walks a repo with `ignore`, applying our extension
//! policy to each file.
//!
//! Discovery only: no file opening, no processing, no threading. Collects the
//! full sorted list of candidate files, then hands it to `process/parallel.rs`.

use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

use crate::error::{LinimError, Result};

pub mod filter;

/// Traverse `root`, pruning ignored paths, and return the sorted list of files
/// that pass both `ignore`'s filtering and our comment-syntax filter.
///
/// Only a hard failure of the root itself returns `Err`; individual entry
/// errors (e.g. a permission-denied subdirectory) are swallowed so one bad file
/// doesn't abort the whole run.
pub fn collect_files(root: &Path) -> Result<Vec<PathBuf>> {
    require_dir(root)?;
    let builder = base_builder(root);

    let mut paths = Vec::new();
    for entry in builder.build() {
        let Ok(entry) = entry else {
            continue; // entry-level errors are non-fatal
        };
        let Some(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue; // dirs descend automatically; symlinks are not followed
        }
        if filter::should_process(entry.path()) {
            paths.push(entry.into_path());
        }
    }

    // Byte-stable, locale-independent ordering for deterministic output.
    paths.sort();
    Ok(paths)
}

/// Find every nested `.linim` state file under `root`, returning the
/// directories that hold one. The root's own `.linim` is excluded.
///
/// Uses the same ignore policy as [`collect_files`], including hidden rules
/// and gitignore whitelists. A whitelist override makes only `.linim` files
/// visible to this walk: directories are still traversed under the normal
/// ignore/hidden rules, while non-`.linim` files are skipped.
pub fn collect_state_dirs(root: &Path) -> Result<Vec<PathBuf>> {
    require_dir(root)?;
    let mut builder = base_builder(root);
    let overrides = ignore::overrides::OverrideBuilder::new(root)
        .add("**/.linim")
        .map_err(|e| LinimError::WalkFailed {
            path: root.to_path_buf(),
            source: e,
        })?
        .build()
        .map_err(|e| LinimError::WalkFailed {
            path: root.to_path_buf(),
            source: e,
        })?;
    builder.overrides(overrides);

    let mut dirs = Vec::new();
    for entry in builder.build() {
        let Ok(entry) = entry else {
            continue;
        };
        let Some(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() || entry.file_name() != std::ffi::OsStr::new(".linim") {
            continue;
        }
        let Some(parent) = entry.path().parent() else {
            continue;
        };
        if parent != root {
            dirs.push(parent.to_path_buf());
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// The shared traversal policy: ignore rules on, symlinks off.
fn base_builder(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(true) // skip dotfiles, matching git's default
        .git_ignore(true) // respect .gitignore
        .git_global(true) // respect the user's global gitignore
        .git_exclude(true) // respect .git/info/exclude
        .ignore(true) // also read .ignore files
        .parents(true) // respect .gitignore in parent directories
        .require_git(false) // apply gitignore rules even outside a git repo
        .follow_links(false); // never follow symlinks
    builder
}

/// Fail fast when the root is missing or is not a directory.
fn require_dir(root: &Path) -> Result<()> {
    match std::fs::metadata(root) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(LinimError::WalkFailed {
            path: root.to_path_buf(),
            source: ignore::Error::from(std::io::Error::new(
                std::io::ErrorKind::NotADirectory,
                "root is not a directory",
            )),
        }),
        Err(e) => Err(LinimError::WalkFailed {
            path: root.to_path_buf(),
            source: ignore::Error::from(e),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn write(root: &Path, rel: &str, contents: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn empty_directory() {
        let dir = tempdir().unwrap();
        assert_eq!(collect_files(dir.path()).unwrap(), Vec::<PathBuf>::new());
    }

    #[test]
    fn single_rust_file() {
        let dir = tempdir().unwrap();
        write(dir.path(), "main.rs", "fn main() {}\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(files, vec![dir.path().join("main.rs")]);
    }

    #[test]
    fn only_comment_capable_files_survive() {
        let dir = tempdir().unwrap();
        write(dir.path(), "main.rs", "fn main() {}\n");
        write(dir.path(), "data.json", "{}\n");
        write(dir.path(), "README.md", "# hi\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(files, vec![dir.path().join("main.rs")]);
    }

    #[test]
    fn gitignore_respected() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".gitignore", "foo.rs\n");
        write(dir.path(), "foo.rs", "// ignored\n");
        write(dir.path(), "bar.rs", "// kept\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(files, vec![dir.path().join("bar.rs")]);
    }

    #[test]
    fn nested_gitignore_respected() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".gitignore", "*.log\n");
        write(dir.path(), "sub/.gitignore", "secret.rs\n");
        write(dir.path(), "a.rs", "// a\n");
        write(dir.path(), "b.log", "log\n");
        write(dir.path(), "sub/c.rs", "// c\n");
        write(dir.path(), "sub/secret.rs", "// secret\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(
            files,
            vec![dir.path().join("a.rs"), dir.path().join("sub/c.rs")]
        );
    }

    #[test]
    fn git_directory_not_walked() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".git/config", "[core]\n");
        write(dir.path(), "a.rs", "// a\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(files, vec![dir.path().join("a.rs")]);
    }

    #[test]
    fn hidden_files_skipped() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".hidden.rs", "// hidden\n");
        write(dir.path(), "a.rs", "// a\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(files, vec![dir.path().join("a.rs")]);
    }

    #[test]
    fn result_is_sorted() {
        let dir = tempdir().unwrap();
        write(dir.path(), "zeta.rs", "// z\n");
        write(dir.path(), "alpha.rs", "// a\n");
        write(dir.path(), "mid.rs", "// m\n");
        let files = collect_files(dir.path()).unwrap();
        let expected: Vec<PathBuf> = ["alpha.rs", "mid.rs", "zeta.rs"]
            .iter()
            .map(|f| dir.path().join(f))
            .collect();
        assert_eq!(files, expected);
    }

    #[test]
    fn root_does_not_exist() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("nope");
        assert!(collect_files(&missing).is_err());
    }

    #[test]
    fn root_is_a_file() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("file.rs");
        fs::write(&file, "// x\n").unwrap();
        assert!(collect_files(&file).is_err());
    }

    #[test]
    fn state_dirs_finds_nested_only() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".linim", "spdx = MIT\n");
        write(dir.path(), "sub/.linim", "spdx = MIT\n");
        write(dir.path(), "sub/deep/.linim", "spdx = MIT\n");
        write(dir.path(), "sub/a.rs", "// a\n");
        let dirs = collect_state_dirs(dir.path()).unwrap();
        assert_eq!(
            dirs,
            vec![
                dir.path().join("sub"),
                dir.path().join("sub/deep"),
            ]
        );
    }

    #[test]
    fn state_dirs_empty_when_only_root_state() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".linim", "spdx = MIT\n");
        assert!(collect_state_dirs(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn state_dirs_respects_gitignore_and_hidden_dirs() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".gitignore", "vendor/\n");
        write(dir.path(), "vendor/.linim", "spdx = MIT\n");
        write(dir.path(), ".hidden/.linim", "spdx = MIT\n");
        write(dir.path(), "sub/.linim", "spdx = MIT\n");
        let dirs = collect_state_dirs(dir.path()).unwrap();
        assert_eq!(dirs, vec![dir.path().join("sub")]);
    }

    #[test]
    fn state_dirs_found_inside_whitelisted_hidden_dir() {
        let dir = tempdir().unwrap();
        write(dir.path(), ".gitignore", "!.config/\n");
        write(dir.path(), ".config/.linim", "spdx = MIT\n");
        write(dir.path(), ".config/a.rs", "// a\n");
        let files = collect_files(dir.path()).unwrap();
        assert_eq!(files, vec![dir.path().join(".config/a.rs")]);
        let dirs = collect_state_dirs(dir.path()).unwrap();
        assert_eq!(dirs, vec![dir.path().join(".config")]);
    }

}
