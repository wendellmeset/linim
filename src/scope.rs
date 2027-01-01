// SPDX-FileCopyrightText: 2026 wendellmeset
// SPDX-License-Identifier: GPL-3.0-or-later

//! Licensing scopes: which `.linim` governs each file.
//!
//! The root `.linim` (or the state resolved for this run) governs the root
//! directory. Every nested `.linim` governs its own directory and everything
//! below it, until a deeper `.linim` takes over. The nearest state wins, so a
//! subfolder with its own `.linim` behaves as if linim had been run there.

use std::path::{Path, PathBuf};

use crate::error::{LinimError, Result};
use crate::license::registry::{self, LicenseEntry};
use crate::license::template;
use crate::process::single::{Context, Mode};
use crate::state::{self, State, STATE_FILE};

/// One licensing decision and the directory it applies to.
pub struct Scope {
    /// Directory this scope governs: the directory holding its `.linim`.
    pub dir: PathBuf,
    /// The stored decision.
    pub state: State,
    /// Registry entry for `state.spdx`.
    pub entry: &'static LicenseEntry,
    /// Header expectations rendered from this scope's decision.
    pub context: Context,
}

impl Scope {
    fn new(dir: PathBuf, state: State, entry: &'static LicenseEntry, mode: Mode) -> Self {
        let context = Context::new(&state.spdx, &state.holder, state.year, mode);
        Scope {
            dir,
            state,
            entry,
            context,
        }
    }

    /// The full `LICENSE` body for this scope's decision.
    pub fn license_text(&self) -> String {
        template::build(self.entry, &self.state.holder, self.state.year)
    }
}

/// The root scope plus every nested `.linim` scope found beneath it.
pub struct Scopes {
    scopes: Vec<Scope>,
}

impl Scopes {
    /// Build the root scope, then one scope per nested `.linim` directory.
    ///
    /// Validates every nested state (format and SPDX identifier) up front so a
    /// broken `.linim` fails the run before anything is written.
    pub fn load(
        root: &Path,
        root_state: State,
        nested_dirs: &[PathBuf],
        mode: Mode,
    ) -> Result<Self> {
        let root_entry = resolve_entry(&root_state, &root.join(STATE_FILE))?;
        let mut scopes = Vec::with_capacity(1 + nested_dirs.len());
        scopes.push(Scope::new(root.to_path_buf(), root_state, root_entry, mode));
        for dir in nested_dirs {
            let path = dir.join(STATE_FILE);
            let state = state::read(dir)?.ok_or_else(|| LinimError::StateFileInvalid {
                path: path.clone(),
                reason: "state file not found".into(),
            })?;
            let entry = resolve_entry(&state, &path)?;
            scopes.push(Scope::new(dir.clone(), state, entry, mode));
        }
        Ok(Scopes { scopes })
    }

    /// Every scope: root first, then nested ones in sorted directory order.
    pub fn iter(&self) -> impl Iterator<Item = &Scope> {
        self.scopes.iter()
    }

    /// The scope governing `file`: the deepest scope directory that is an
    /// ancestor of the file.
    pub fn for_file(&self, file: &Path) -> &Scope {
        self.scopes
            .iter()
            .filter(|scope| file.starts_with(&scope.dir))
            .max_by_key(|scope| scope.dir.components().count())
            .expect("root scope is always an ancestor of walked files")
    }

    /// The header context for `file`, or `None` when its scope opted out via
    /// `headers = false`.
    pub fn context_for(&self, file: &Path) -> Option<&Context> {
        let scope = self.for_file(file);
        scope.state.headers_enabled.then_some(&scope.context)
    }
}

fn resolve_entry(state: &State, path: &Path) -> Result<&'static LicenseEntry> {
    registry::by_spdx(&state.spdx).map_err(|_| LinimError::StateFileInvalid {
        path: path.to_path_buf(),
        reason: format!("unknown license: {}", state.spdx),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn state(spdx: &str, holder: &str, headers_enabled: bool) -> State {
        let mut s = State::new(spdx.into(), holder.into(), 2026);
        s.headers_enabled = headers_enabled;
        s
    }

    fn write_state(dir: &Path, spdx: &str, holder: &str, headers_enabled: bool) {
        state::write(dir, &state(spdx, holder, headers_enabled)).unwrap();
    }

    #[test]
    fn root_only_scope_governs_every_file() {
        let dir = tempdir().unwrap();
        let scopes = Scopes::load(
            dir.path(),
            state("MIT", "root", true),
            &[],
            Mode::Write,
        )
        .unwrap();
        let file = dir.path().join("src/a.rs");
        assert_eq!(scopes.for_file(&file).state.holder, "root");
        assert!(scopes.context_for(&file).is_some());
    }

    #[test]
    fn nearest_nested_scope_wins() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        let deep = sub.join("deep");
        std::fs::create_dir_all(&deep).unwrap();
        write_state(&sub, "Apache-2.0", "sub", true);
        write_state(&deep, "GPL-3.0-only", "deep", true);

        let scopes = Scopes::load(
            dir.path(),
            state("MIT", "root", true),
            &[sub.clone(), deep.clone()],
            Mode::Write,
        )
        .unwrap();

        let root_file = dir.path().join("a.rs");
        let sub_file = sub.join("b.rs");
        let deep_file = deep.join("c.rs");
        assert_eq!(scopes.for_file(&root_file).state.holder, "root");
        assert_eq!(scopes.for_file(&sub_file).state.holder, "sub");
        assert_eq!(scopes.for_file(&deep_file).state.holder, "deep");
        assert_eq!(scopes.for_file(&deep_file).state.spdx, "GPL-3.0-only");
    }

    #[test]
    fn prefix_collision_is_not_a_match() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        let sibling = dir.path().join("subway");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&sibling).unwrap();
        write_state(&sub, "Apache-2.0", "sub", true);

        let scopes = Scopes::load(
            dir.path(),
            state("MIT", "root", true),
            &[sub],
            Mode::Write,
        )
        .unwrap();
        assert_eq!(
            scopes.for_file(&sibling.join("x.rs")).state.holder,
            "root"
        );
    }

    #[test]
    fn headers_false_hides_context() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("vendor");
        std::fs::create_dir_all(&sub).unwrap();
        write_state(&sub, "MIT", "vendor", false);

        let scopes = Scopes::load(
            dir.path(),
            state("MIT", "root", true),
            std::slice::from_ref(&sub),
            Mode::Write,
        )
        .unwrap();
        assert!(scopes.context_for(&dir.path().join("a.rs")).is_some());
        assert!(scopes.context_for(&sub.join("lib.rs")).is_none());
    }

    #[test]
    fn relative_paths_match_like_the_walker_yields_them() {
        let mit = registry::by_spdx("MIT").unwrap();
        let scopes = Scopes {
            scopes: vec![
                Scope::new(PathBuf::from("."), state("MIT", "root", true), mit, Mode::Write),
                Scope::new(PathBuf::from("./sub"), state("MIT", "sub", true), mit, Mode::Write),
            ],
        };
        assert_eq!(
            scopes.for_file(Path::new("./a.rs")).state.holder,
            "root"
        );
        assert_eq!(
            scopes.for_file(Path::new("./sub/a.rs")).state.holder,
            "sub"
        );
    }

    #[test]
    fn unknown_nested_license_names_the_state_file() {
        let dir = tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        write_state(&sub, "NOPE", "sub", true);

        let err = Scopes::load(
            dir.path(),
            state("MIT", "root", true),
            std::slice::from_ref(&sub),
            Mode::Write,
        )
        .err()
        .expect("unknown nested license must fail");
        let msg = err.to_string();
        assert!(msg.contains("unknown license: NOPE"), "{msg}");
        assert!(msg.contains(&sub.join(STATE_FILE).display().to_string()), "{msg}");
    }

    #[test]
    fn license_text_uses_scope_holder_and_license() {
        let dir = tempdir().unwrap();
        let scopes = Scopes::load(
            dir.path(),
            state("MIT", "Alice", true),
            &[],
            Mode::Write,
        )
        .unwrap();
        let text = scopes.iter().next().unwrap().license_text();
        assert!(text.contains("MIT License"), "{text}");
        assert!(text.contains("Copyright (c) 2026 Alice"), "{text}");
    }
}
