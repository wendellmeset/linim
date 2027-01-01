// SPDX-FileCopyrightText: 2026 wendellmeset
// SPDX-License-Identifier: GPL-3.0-or-later

//! End-to-end tests: run the actual `linim` binary against scratch repos.
//!
//! Interactive flows are avoided by pre-populating `.linim`, so no picker or
//! prompt runs. The non-tty stdin (a pipe) makes interactive-only flows fail
//! fast with `PromptFailed`, which is itself asserted in one test.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::tempdir;

const STATE: &str = "# linim project state\nspdx = MIT\nholder = wendellmeset\nyear = 2026\nheaders = true\n";

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_linim")
}

fn write_state(dir: &Path) {
    fs::write(dir.join(".linim"), STATE).unwrap();
}

fn run(dir: &Path, flags: &[&str]) -> Output {
    Command::new(bin())
        .args(flags)
        .arg(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn fresh_repo_adds_header_and_license() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 1, updated 1, skipped 0."));

    let rs = fs::read_to_string(dir.path().join("main.rs")).unwrap();
    assert!(rs.starts_with("// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n"));

    let license = fs::read_to_string(dir.path().join("LICENSE")).unwrap();
    assert!(license.contains("Copyright (c) 2026 wendellmeset"));
    assert!(license.contains("MIT License"));

    assert!(dir.path().join(".linim").exists());
}

#[test]
fn second_run_is_idempotent() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    let before = b"// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\nfn main() {}\n";
    fs::write(dir.path().join("main.rs"), before).unwrap();

    let out = run(dir.path(), &[]);
    assert!(out.status.success());
    assert!(stdout(&out).contains("Scanned 1, updated 0, skipped 1."));
    assert_eq!(fs::read(dir.path().join("main.rs")).unwrap(), before);
}

#[test]
fn no_headers_leaves_files_alone() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &["--no-headers"]);
    assert!(out.status.success());
    // No summary line at all: the run short-circuits before walking.
    assert_eq!(stdout(&out), "");

    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert!(dir.path().join("LICENSE").exists());
}

#[test]
fn new_with_no_tty_fails_cleanly_and_modifies_nothing() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &["--new"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("stdin is not a terminal"));

    // The picker fails before any writes happen.
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert!(!dir.path().join("LICENSE").exists());
}

#[test]
fn ambiguous_header_reported() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(
        dir.path().join("main.rs"),
        "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\n// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: Apache-2.0\n\nfn main() {}\n",
    )
    .unwrap();

    let out = run(dir.path(), &[]);
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("Ambiguous header (skipped):"));
    assert!(text.contains("main.rs"));
    assert!(text.contains("2 license headers at lines 0, 3"));
}

#[test]
fn nonexistent_path_errors() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("nope");
    let out = run(&missing, &[]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("path is not a directory"));
}

#[test]
fn crlf_file_keeps_crlf_header() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), b"fn main() {}\r\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let bytes = fs::read(dir.path().join("main.rs")).unwrap();
    assert_eq!(
        bytes,
        b"// SPDX-FileCopyrightText: 2026 wendellmeset\r\n// SPDX-License-Identifier: MIT\r\n\r\nfn main() {}\r\n"
    );

    let again = run(dir.path(), &[]);
    assert!(again.status.success());
    assert!(stdout(&again).contains("updated 0, skipped 1"));
    assert_eq!(fs::read(dir.path().join("main.rs")).unwrap(), bytes);
}

#[test]
fn check_passes_when_headers_are_correct_and_writes_nothing() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    let header =
        "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\nfn main() {}\n";
    fs::write(dir.path().join("main.rs"), header).unwrap();

    let out = run(dir.path(), &["--check"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("Scanned 1, up to date 1, need update 0."), "{text}");
    assert_eq!(fs::read_to_string(dir.path().join("main.rs")).unwrap(), header);
    assert_eq!(fs::read_to_string(dir.path().join(".linim")).unwrap(), STATE);
    // Check is read-only: it must not materialize LICENSE.
    assert!(!dir.path().join("LICENSE").exists());
}

#[test]
fn check_fails_on_missing_header_without_writing() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &["--check"]);
    assert!(!out.status.success());
    let text = stdout(&out);
    assert!(text.contains("need update 1"), "{text}");
    assert!(text.contains("Missing or incorrect header:"), "{text}");
    assert!(text.contains("main.rs"), "{text}");
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert!(!dir.path().join("LICENSE").exists());
}

#[test]
fn check_fails_on_wrong_header_without_writing() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    let wrong =
        "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: Apache-2.0\n\nfn main() {}\n";
    fs::write(dir.path().join("main.rs"), wrong).unwrap();

    let out = run(dir.path(), &["--check"]);
    assert!(!out.status.success());
    assert!(stdout(&out).contains("need update 1"), "{}", stdout(&out));
    assert_eq!(fs::read_to_string(dir.path().join("main.rs")).unwrap(), wrong);
}

#[test]
fn check_fails_on_ambiguous_header_without_writing() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    let ambiguous = "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\n// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: Apache-2.0\n\nfn main() {}\n";
    fs::write(dir.path().join("main.rs"), ambiguous).unwrap();

    let out = run(dir.path(), &["--check"]);
    assert!(!out.status.success());
    let text = stdout(&out);
    assert!(text.contains("Ambiguous header (skipped):"), "{text}");
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        ambiguous
    );
}

#[test]
fn check_requires_state_file() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &["--check"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("no .linim state file found"),
        "stderr: {}",
        stderr(&out)
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert!(!dir.path().join("LICENSE").exists());
}

#[test]
fn check_license_override_sets_expected_license() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    let mit = "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\nfn main() {}\n";
    fs::write(dir.path().join("main.rs"), mit).unwrap();

    let out = run(dir.path(), &["--check", "--license", "Apache-2.0"]);
    assert!(!out.status.success());
    assert!(stdout(&out).contains("need update 1"), "{}", stdout(&out));
    assert_eq!(fs::read_to_string(dir.path().join("main.rs")).unwrap(), mit);
}

#[test]
fn verbose_lists_updated_files_to_stderr() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("a.rs"), "fn a() {}\n").unwrap();
    fs::write(dir.path().join("b.rs"), "fn b() {}\n").unwrap();

    let out = run(dir.path(), &["--verbose"]);
    assert!(out.status.success());
    let err = stderr(&out);
    assert!(err.contains("updated: a.rs"), "stderr: {err}");
    assert!(err.contains("updated: b.rs"), "stderr: {err}");
    // In the same (sorted) order as the walker yields them.
    let pos_a = err.find("updated: a.rs").unwrap();
    let pos_b = err.find("updated: b.rs").unwrap();
    assert!(pos_a < pos_b, "stderr: {err}");

    // Without --verbose, no update lines at all.
    let quiet = run(dir.path(), &[]);
    assert!(!stderr(&quiet).contains("updated:"));
}

#[test]
fn license_flag_switches_license_without_prompt() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(
        dir.path().join("main.rs"),
        "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\nfn main() {}\n",
    )
    .unwrap();

    let out = run(
        dir.path(),
        &[
            "--license",
            "Apache-2.0",
            "--author",
            "wendellmeset",
            "--year",
            "2026",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 1, updated 1, skipped 0."));

    let rs = fs::read_to_string(dir.path().join("main.rs")).unwrap();
    assert!(rs.contains("SPDX-License-Identifier: Apache-2.0"), "{rs}");
    let state = fs::read_to_string(dir.path().join(".linim")).unwrap();
    assert!(state.contains("spdx = Apache-2.0"), "{state}");
    let license = fs::read_to_string(dir.path().join("LICENSE")).unwrap();
    assert!(license.contains("Apache License"), "{license}");
}

#[test]
fn unknown_license_flag_fails_before_writing() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    let before =
        "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\nfn main() {}\n";
    fs::write(dir.path().join("main.rs"), before).unwrap();

    let out = run(
        dir.path(),
        &["--license", "NOPE", "--author", "wendellmeset"],
    );
    assert!(!out.status.success());
    assert!(stderr(&out).contains("license not found: NOPE"), "stderr: {}", stderr(&out));
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        before
    );
    assert!(!dir.path().join("LICENSE").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join(".linim")).unwrap(),
        STATE
    );
}

#[test]
fn new_with_license_without_author_is_rejected() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &["--new", "--license", "MIT"]);
    assert!(!out.status.success());
    assert!(
        stderr(&out).contains("--license requires --author"),
        "stderr: {}",
        stderr(&out)
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert!(!dir.path().join("LICENSE").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join(".linim")).unwrap(),
        STATE
    );
}

#[test]
fn non_interactive_new_writes_everything() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(
        dir.path(),
        &[
            "--new",
            "--license",
            "MIT",
            "--author",
            "alice",
            "--year",
            "2025",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 1, updated 1, skipped 0."));

    let rs = fs::read_to_string(dir.path().join("main.rs")).unwrap();
    assert!(
        rs.starts_with(
            "// SPDX-FileCopyrightText: 2025 alice\n// SPDX-License-Identifier: MIT\n"
        ),
        "{rs}"
    );

    let license = fs::read_to_string(dir.path().join("LICENSE")).unwrap();
    assert!(license.contains("Copyright (c) 2025 alice"), "{license}");

    let state = fs::read_to_string(dir.path().join(".linim")).unwrap();
    assert!(state.contains("spdx = MIT"), "{state}");
    assert!(state.contains("holder = alice"), "{state}");
    assert!(state.contains("year = 2025"), "{state}");
}

#[test]
fn non_interactive_year_defaults_to_current_year() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(
        dir.path(),
        &["--license", "MIT", "--author", "alice"],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));

    let year = linim::helpers::current_year();
    let state = fs::read_to_string(dir.path().join(".linim")).unwrap();
    assert!(state.contains(&format!("year = {year}")), "{state}");
    let rs = fs::read_to_string(dir.path().join("main.rs")).unwrap();
    assert!(
        rs.starts_with(&format!(
            "// SPDX-FileCopyrightText: {year} alice\n// SPDX-License-Identifier: MIT\n"
        )),
        "{rs}"
    );
}

#[test]
fn non_interactive_flags_require_each_other() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let author_only = run(dir.path(), &["--author", "alice"]);
    assert!(!author_only.status.success());
    assert!(
        stderr(&author_only).contains("--author requires --license"),
        "stderr: {}",
        stderr(&author_only)
    );

    let year_only = run(dir.path(), &["--year", "2025"]);
    assert!(!year_only.status.success());
    assert!(
        stderr(&year_only).contains("--year requires"),
        "stderr: {}",
        stderr(&year_only)
    );

    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
    assert!(!dir.path().join("LICENSE").exists());
}

#[test]
fn existing_recognized_license_reaches_copyright_prompt() {
    // A repo with a recognized LICENSE but no `.linim` skips the license
    // picker (detect wiring) and proceeds to the copyright prompt, which
    // fails on non-tty stdin, proving the picker was never reached.
    let dir = tempdir().unwrap();
    let entry = linim::license::registry::by_spdx("GPL-3.0-only").unwrap();
    fs::write(dir.path().join("LICENSE"), entry.body).unwrap();
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("stdin is not a terminal"));
    // Nothing modified: no .linim, no header, LICENSE untouched.
    assert!(!dir.path().join(".linim").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("main.rs")).unwrap(),
        "fn main() {}\n"
    );
}

fn state_text(spdx: &str, holder: &str, year: u16, headers: bool) -> String {
    format!(
        "# linim project state\nspdx = {spdx}\nholder = {holder}\nyear = {year}\nheaders = {}\n",
        if headers { "true" } else { "false" }
    )
}

fn write_nested_state(dir: &Path, rel: &str, spdx: &str, holder: &str, year: u16, headers: bool) {
    let sub = dir.join(rel);
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join(".linim"), state_text(spdx, holder, year, headers)).unwrap();
}

#[test]
fn root_run_respects_nested_linim_scopes() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "sub", "Apache-2.0", "Sub", 2025, true);
    write_nested_state(dir.path(), "sub/deep", "GPL-3.0-only", "Deep", 2024, true);
    fs::create_dir_all(dir.path().join("sub/deep")).unwrap();
    fs::write(dir.path().join("root.rs"), "fn r() {}\n").unwrap();
    fs::write(dir.path().join("sub/s.rs"), "fn s() {}\n").unwrap();
    fs::write(dir.path().join("sub/deep/d.rs"), "fn d() {}\n").unwrap();

    let sub_state_before = fs::read_to_string(dir.path().join("sub/.linim")).unwrap();
    let out = run(dir.path(), &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 3, updated 3, skipped 0."));

    let root_rs = fs::read_to_string(dir.path().join("root.rs")).unwrap();
    assert!(
        root_rs.starts_with(
            "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n"
        ),
        "{root_rs}"
    );

    let sub_rs = fs::read_to_string(dir.path().join("sub/s.rs")).unwrap();
    assert!(
        sub_rs.starts_with("// SPDX-FileCopyrightText: 2025 Sub\n// SPDX-License-Identifier: Apache-2.0\n"),
        "{sub_rs}"
    );

    let deep_rs = fs::read_to_string(dir.path().join("sub/deep/d.rs")).unwrap();
    assert!(
        deep_rs.starts_with("// SPDX-FileCopyrightText: 2024 Deep\n// SPDX-License-Identifier: GPL-3.0-only\n"),
        "{deep_rs}"
    );

    assert!(fs::read_to_string(dir.path().join("LICENSE")).unwrap().contains("MIT License"));
    let sub_license = fs::read_to_string(dir.path().join("sub/LICENSE")).unwrap();
    assert!(sub_license.contains("Apache License"), "{sub_license}");
    assert!(sub_license.contains("Copyright 2025 Sub"), "{sub_license}");
    assert!(fs::read_to_string(dir.path().join("sub/deep/LICENSE"))
        .unwrap()
        .contains("GNU GENERAL PUBLIC LICENSE"));

    // Nested state files are read-only inputs: the root run must not rewrite them.
    assert_eq!(
        fs::read_to_string(dir.path().join("sub/.linim")).unwrap(),
        sub_state_before
    );

    let again = run(dir.path(), &[]);
    assert!(again.status.success(), "stderr: {}", stderr(&again));
    assert!(stdout(&again).contains("Scanned 3, updated 0, skipped 3."));
}

#[test]
fn root_flags_affect_only_root_scope() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "sub", "Apache-2.0", "Sub", 2025, true);
    fs::write(dir.path().join("root.rs"), "fn r() {}\n").unwrap();
    fs::write(dir.path().join("sub/s.rs"), "fn s() {}\n").unwrap();
    let sub_state_before = fs::read_to_string(dir.path().join("sub/.linim")).unwrap();

    let out = run(
        dir.path(),
        &[
            "--license",
            "GPL-3.0-or-later",
            "--author",
            "Root",
            "--year",
            "2026",
        ],
    );
    assert!(out.status.success(), "stderr: {}", stderr(&out));

    let root_rs = fs::read_to_string(dir.path().join("root.rs")).unwrap();
    assert!(
        root_rs.starts_with(
            "// SPDX-FileCopyrightText: 2026 Root\n// SPDX-License-Identifier: GPL-3.0-or-later\n"
        ),
        "{root_rs}"
    );
    let sub_rs = fs::read_to_string(dir.path().join("sub/s.rs")).unwrap();
    assert!(
        sub_rs.starts_with("// SPDX-FileCopyrightText: 2025 Sub\n// SPDX-License-Identifier: Apache-2.0\n"),
        "{sub_rs}"
    );
    let sub_license = fs::read_to_string(dir.path().join("sub/LICENSE")).unwrap();
    assert!(sub_license.contains("Copyright 2025 Sub"), "{sub_license}");
    assert_eq!(
        fs::read_to_string(dir.path().join("sub/.linim")).unwrap(),
        sub_state_before
    );
}

#[test]
fn nested_headers_false_leaves_subtree_alone_but_syncs_license() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "vendor", "Apache-2.0", "Vendor", 2025, false);
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.path().join("vendor/v.rs"), "fn v() {}\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 1, updated 1, skipped 0."), "{}", stdout(&out));

    assert_eq!(
        fs::read_to_string(dir.path().join("vendor/v.rs")).unwrap(),
        "fn v() {}\n"
    );
    let vendor_license = fs::read_to_string(dir.path().join("vendor/LICENSE")).unwrap();
    assert!(vendor_license.contains("Apache License"), "{vendor_license}");
    assert!(vendor_license.contains("Copyright 2025 Vendor"), "{vendor_license}");

    // `--check` also leaves the opted-out subtree alone.
    let check = run(dir.path(), &["--check"]);
    assert!(check.status.success(), "stderr: {}", stderr(&check));
    assert!(stdout(&check).contains("Scanned 1, up to date 1, need update 0."), "{}", stdout(&check));
}

#[test]
fn check_from_root_uses_each_scopes_expected_header() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "sub", "Apache-2.0", "Sub", 2025, true);
    fs::write(
        dir.path().join("root.rs"),
        "// SPDX-FileCopyrightText: 2026 wendellmeset\n// SPDX-License-Identifier: MIT\n\nfn r() {}\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("sub/s.rs"),
        "// SPDX-FileCopyrightText: 2025 Sub\n// SPDX-License-Identifier: Apache-2.0\n\nfn s() {}\n",
    )
    .unwrap();

    let ok = run(dir.path(), &["--check"]);
    assert!(ok.status.success(), "stderr: {}\nstdout: {}", stderr(&ok), stdout(&ok));
    assert!(stdout(&ok).contains("Scanned 2, up to date 2, need update 0."), "{}", stdout(&ok));

    // `--license` overrides the root scope only; the nested scope keeps Apache.
    let overridden = run(dir.path(), &["--check", "--license", "Apache-2.0"]);
    assert!(!overridden.status.success());
    let text = stdout(&overridden);
    assert!(text.contains("need update 1"), "{text}");
    assert!(text.contains("  root.rs"), "{text}");
    assert!(!text.contains("sub/s.rs"), "{text}");
}

#[test]
fn subfolder_run_then_root_run_respects_it() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join(".gitignore"), "ignored.rs\n").unwrap();
    fs::write(dir.path().join("root.rs"), "fn r() {}\n").unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("sub/s.rs"), "fn s() {}\n").unwrap();
    fs::write(dir.path().join("sub/ignored.rs"), "fn i() {}\n").unwrap();

    // Running inside the subfolder acts on that folder alone, as before.
    let sub_out = Command::new(bin())
        .args(["--license", "MIT", "--author", "Sub", "--year", "2025"])
        .arg(".")
        .current_dir(dir.path().join("sub"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(sub_out.status.success(), "stderr: {}", stderr(&sub_out));
    assert!(dir.path().join("sub/.linim").exists());
    assert!(dir.path().join("sub/LICENSE").exists());
    assert!(!dir.path().join(".linim").exists());
    assert!(!dir.path().join("LICENSE").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("root.rs")).unwrap(),
        "fn r() {}\n"
    );
    let sub_rs = fs::read_to_string(dir.path().join("sub/s.rs")).unwrap();
    assert!(sub_rs.contains("SPDX-License-Identifier: MIT"), "{sub_rs}");

    // A later root run honours the subfolder's `.linim`.
    let root_out = run(
        dir.path(),
        &[
            "--license",
            "Apache-2.0",
            "--author",
            "Root",
            "--year",
            "2026",
        ],
    );
    assert!(root_out.status.success(), "stderr: {}", stderr(&root_out));
    let root_rs = fs::read_to_string(dir.path().join("root.rs")).unwrap();
    assert!(root_rs.contains("SPDX-License-Identifier: Apache-2.0"), "{root_rs}");
    assert!(root_rs.contains("2026 Root"), "{root_rs}");

    let sub_rs_after = fs::read_to_string(dir.path().join("sub/s.rs")).unwrap();
    assert!(sub_rs_after.contains("SPDX-License-Identifier: MIT"), "{sub_rs_after}");
    assert!(sub_rs_after.contains("2025 Sub"), "{sub_rs_after}");
    assert!(fs::read_to_string(dir.path().join("sub/LICENSE")).unwrap().contains("MIT License"));
    assert!(fs::read_to_string(dir.path().join("LICENSE")).unwrap().contains("Apache License"));
    // Gitignored files stay untouched.
    assert_eq!(
        fs::read_to_string(dir.path().join("sub/ignored.rs")).unwrap(),
        "fn i() {}\n"
    );

    let check = run(dir.path(), &["--check"]);
    assert!(check.status.success(), "stderr: {}\nstdout: {}", stderr(&check), stdout(&check));
}

#[test]
fn invalid_nested_state_fails_before_any_writes() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("sub/.linim"), "spdx = MIT\nnot a key value line\n").unwrap();
    fs::write(dir.path().join("root.rs"), "fn r() {}\n").unwrap();
    fs::write(dir.path().join("sub/s.rs"), "fn s() {}\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("sub/.linim"), "stderr: {err}");
    assert!(err.contains("expected `key = value`"), "stderr: {err}");
    assert_eq!(fs::read_to_string(dir.path().join("root.rs")).unwrap(), "fn r() {}\n");
    assert_eq!(fs::read_to_string(dir.path().join("sub/s.rs")).unwrap(), "fn s() {}\n");
    assert!(!dir.path().join("LICENSE").exists());
    assert!(!dir.path().join("sub/LICENSE").exists());
}

#[test]
fn nested_unknown_license_names_the_state_file() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "sub", "NOPE", "Sub", 2025, true);
    fs::write(dir.path().join("main.rs"), "fn main() {}\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("sub/.linim"), "stderr: {err}");
    assert!(err.contains("unknown license: NOPE"), "stderr: {err}");
    assert_eq!(fs::read_to_string(dir.path().join("main.rs")).unwrap(), "fn main() {}\n");
    assert!(!dir.path().join("LICENSE").exists());
}

#[test]
fn root_no_headers_syncs_nested_licenses_without_touching_headers() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "sub", "Apache-2.0", "Sub", 2025, true);
    fs::write(dir.path().join("root.rs"), "fn r() {}\n").unwrap();
    fs::write(dir.path().join("sub/s.rs"), "fn s() {}\n").unwrap();
    let sub_state_before = fs::read_to_string(dir.path().join("sub/.linim")).unwrap();

    let out = run(dir.path(), &["--no-headers"]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert_eq!(fs::read_to_string(dir.path().join("root.rs")).unwrap(), "fn r() {}\n");
    assert_eq!(fs::read_to_string(dir.path().join("sub/s.rs")).unwrap(), "fn s() {}\n");
    assert!(dir.path().join("LICENSE").exists());
    let sub_license = fs::read_to_string(dir.path().join("sub/LICENSE")).unwrap();
    assert!(sub_license.contains("Apache License"), "{sub_license}");
    assert!(sub_license.contains("Copyright 2025 Sub"), "{sub_license}");
    assert_eq!(
        fs::read_to_string(dir.path().join("sub/.linim")).unwrap(),
        sub_state_before
    );
}

#[test]
fn nested_state_inside_whitelisted_hidden_dir_is_respected() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    fs::write(dir.path().join(".gitignore"), "!.config/\n").unwrap();
    write_nested_state(dir.path(), ".config", "Apache-2.0", "Hidden", 2025, true);
    fs::write(dir.path().join(".config/a.rs"), "fn a() {}\n").unwrap();

    let out = run(dir.path(), &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 1, updated 1, skipped 0."), "{}", stdout(&out));

    let rs = fs::read_to_string(dir.path().join(".config/a.rs")).unwrap();
    assert!(
        rs.starts_with("// SPDX-FileCopyrightText: 2025 Hidden\n// SPDX-License-Identifier: Apache-2.0\n"),
        "{rs}"
    );
    let license = fs::read_to_string(dir.path().join(".config/LICENSE")).unwrap();
    assert!(license.contains("Apache License"), "{license}");
    assert!(license.contains("Copyright 2025 Hidden"), "{license}");
}

#[test]
fn trailing_slash_path_matches_nested_scopes() {
    let dir = tempdir().unwrap();
    write_state(dir.path());
    write_nested_state(dir.path(), "sub", "Apache-2.0", "Sub", 2025, true);
    fs::write(dir.path().join("root.rs"), "fn r() {}\n").unwrap();
    fs::write(dir.path().join("sub/s.rs"), "fn s() {}\n").unwrap();

    let path = PathBuf::from(format!("{}/", dir.path().display()));
    let out = run(&path, &[]);
    assert!(out.status.success(), "stderr: {}", stderr(&out));
    assert!(stdout(&out).contains("Scanned 2, updated 2, skipped 0."), "{}", stdout(&out));

    let root_rs = fs::read_to_string(dir.path().join("root.rs")).unwrap();
    assert!(root_rs.contains("SPDX-License-Identifier: MIT"), "{root_rs}");
    let sub_rs = fs::read_to_string(dir.path().join("sub/s.rs")).unwrap();
    assert!(sub_rs.contains("SPDX-License-Identifier: Apache-2.0"), "{sub_rs}");
    assert!(fs::read_to_string(dir.path().join("sub/LICENSE")).unwrap().contains("Apache License"));
}
