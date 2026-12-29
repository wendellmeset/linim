// SPDX-FileCopyrightText: 2026 wendellmeset
// SPDX-License-Identifier: GPL-3.0-or-later

//! Argument surface and parsing.
//!
//! `clap` handles usage errors (prints to stderr, exits non-zero) and `--help`
//! (prints, exits 0) automatically via the derive macro, so `parse()` returns
//! `Args` rather than `Result`.

use std::path::PathBuf;

use clap::Parser;

use crate::cli::help;
use crate::helpers;

/// The parsed command-line arguments.
#[derive(Parser, Debug, PartialEq, Eq)]
#[command(version, about = help::LONG_ABOUT)]
pub struct Args {
    /// Reconfigure from scratch, bypassing `.linim` and any existing `LICENSE`.
    #[arg(long, help = help::NEW_HELP)]
    pub new: bool,

    /// Write or update `LICENSE` only; do not touch source file headers.
    #[arg(long, help = help::NO_HEADERS_HELP)]
    pub no_headers: bool,

    /// Select the license by SPDX identifier instead of the interactive picker.
    #[arg(long, value_name = "SPDX", help = help::LICENSE_HELP)]
    pub license: Option<String>,

    /// Copyright holder name for non-interactive mode.
    #[arg(
        long,
        value_name = "NAME",
        value_parser = parse_author_arg,
        conflicts_with = "check",
        help = help::AUTHOR_HELP
    )]
    pub author: Option<String>,

    /// Copyright year for non-interactive mode (defaults to the current year).
    #[arg(
        long,
        value_name = "YEAR",
        value_parser = parse_year_arg,
        conflicts_with = "check",
        help = help::YEAR_HELP
    )]
    pub year: Option<u16>,

    /// Emit one line per updated file to stderr.
    #[arg(long, help = help::VERBOSE_HELP)]
    pub verbose: bool,

    /// Check headers without writing; exit non-zero on any drift.
    #[arg(
        long,
        help = help::CHECK_HELP,
        conflicts_with_all = ["new", "no_headers"]
    )]
    pub check: bool,

    /// The directory to operate on.
    #[arg(default_value = ".", help = help::PATH_HELP)]
    pub path: PathBuf,
}

impl Args {
    /// Validate combinations clap's static `requires`/`conflicts` cannot express.
    ///
    /// Non-interactive mode is all-or-nothing: `--license` needs `--author`,
    /// `--author` needs `--license`, and `--year` is only meaningful with both.
    /// `--check` is exempt: there `--license` is a read-only override.
    pub fn validate(&self) -> Result<(), String> {
        if self.check {
            return Ok(());
        }
        if self.license.is_some() && self.author.is_none() {
            return Err("--license requires --author (use both for non-interactive \
                        mode, or neither for interactive mode)"
                .to_string());
        }
        if self.author.is_some() && self.license.is_none() {
            return Err("--author requires --license (use both for non-interactive \
                        mode, or neither for interactive mode)"
                .to_string());
        }
        if self.year.is_some() && self.author.is_none() {
            return Err("--year requires --author and --license".to_string());
        }
        Ok(())
    }
}

/// Parse the process arguments and validate flag combinations.
pub fn parse() -> Args {
    use clap::CommandFactory;
    let args = Args::parse();
    if let Err(message) = args.validate() {
        Args::command()
            .error(clap::error::ErrorKind::MissingRequiredArgument, message)
            .exit();
    }
    args
}

/// Accept a non-empty copyright holder name, trimming surrounding whitespace.
fn parse_author_arg(s: &str) -> Result<String, String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        Err("copyright holder cannot be empty".to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

/// Accept a single 4-digit year between 1000 and 9999.
fn parse_year_arg(s: &str) -> Result<u16, String> {
    let trimmed = s.trim();
    if trimmed.len() == 4
        && let Some(year) = helpers::parse_year(trimmed)
    {
        return Ok(year);
    }
    Err(format!("invalid year '{s}': expected a 4-digit year"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_from(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(args)
    }

    fn parse_ok(args: &[&str]) -> Result<Args, String> {
        let a = Args::try_parse_from(args).map_err(|e| e.to_string())?;
        a.validate()?;
        Ok(a)
    }

    #[test]
    fn defaults() {
        let a = parse_from(&["linim"]).unwrap();
        assert!(!a.new);
        assert!(!a.no_headers);
        assert!(!a.check);
        assert_eq!(a.license, None);
        assert_eq!(a.author, None);
        assert_eq!(a.year, None);
        assert_eq!(a.path, PathBuf::from("."));
    }

    #[test]
    fn new_flag() {
        let a = parse_from(&["linim", "--new"]).unwrap();
        assert!(a.new);
        assert!(!a.no_headers);
    }

    #[test]
    fn no_headers_flag() {
        let a = parse_from(&["linim", "--no-headers"]).unwrap();
        assert!(a.no_headers);
        assert!(!a.new);
    }

    #[test]
    fn both_flags_combine() {
        let a = parse_from(&["linim", "--new", "--no-headers"]).unwrap();
        assert!(a.new);
        assert!(a.no_headers);
    }

    #[test]
    fn license_flag() {
        let a = parse_ok(&["linim", "--license", "MIT", "--author", "wendellmeset"]).unwrap();
        assert_eq!(a.license.as_deref(), Some("MIT"));
        assert_eq!(a.author.as_deref(), Some("wendellmeset"));
        assert_eq!(a.year, None);
    }

    #[test]
    fn license_flag_with_new_and_path() {
        let a = parse_ok(&[
            "linim",
            "--new",
            "--license",
            "GPL-3.0-or-later",
            "--author",
            "wendellmeset",
            "src",
        ])
        .unwrap();
        assert!(a.new);
        assert_eq!(a.license.as_deref(), Some("GPL-3.0-or-later"));
        assert_eq!(a.author.as_deref(), Some("wendellmeset"));
        assert_eq!(a.path, PathBuf::from("src"));
    }

    #[test]
    fn license_flag_requires_a_value() {
        assert!(parse_from(&["linim", "--license"]).is_err());
    }

    #[test]
    fn license_without_author_is_invalid() {
        let a = parse_from(&["linim", "--license", "MIT"]).unwrap();
        let err = a.validate().unwrap_err();
        assert!(err.contains("--license requires --author"), "{err}");
    }

    #[test]
    fn author_without_license_is_invalid() {
        let a = parse_from(&["linim", "--author", "wendellmeset"]).unwrap();
        let err = a.validate().unwrap_err();
        assert!(err.contains("--author requires --license"), "{err}");
    }

    #[test]
    fn year_without_author_or_license_is_invalid() {
        let a = parse_from(&["linim", "--year", "2025"]).unwrap();
        let err = a.validate().unwrap_err();
        assert!(err.contains("--year requires"), "{err}");
    }

    #[test]
    fn author_and_year_combine_with_license() {
        let a = parse_ok(&[
            "linim",
            "--license",
            "MIT",
            "--author",
            "  wendellmeset  ",
            "--year",
            "2025",
        ])
        .unwrap();
        assert_eq!(a.author.as_deref(), Some("wendellmeset"));
        assert_eq!(a.year, Some(2025));
    }

    #[test]
    fn empty_author_is_rejected() {
        assert!(parse_from(&["linim", "--license", "MIT", "--author", "   "]).is_err());
    }

    #[test]
    fn malformed_year_is_rejected() {
        assert!(
            parse_from(&["linim", "--license", "MIT", "--author", "x", "--year", "20",]).is_err()
        );
        assert!(
            parse_from(&[
                "linim",
                "--license",
                "MIT",
                "--author",
                "x",
                "--year",
                "abcd",
            ])
            .is_err()
        );
    }

    #[test]
    fn author_conflicts_with_check() {
        assert!(parse_from(&["linim", "--check", "--license", "MIT", "--author", "x",]).is_err());
    }

    #[test]
    fn year_conflicts_with_check() {
        assert!(parse_from(&["linim", "--check", "--year", "2025"]).is_err());
    }

    #[test]
    fn check_flag() {
        let a = parse_from(&["linim", "--check"]).unwrap();
        assert!(a.check);
    }

    #[test]
    fn check_conflicts_with_new() {
        assert!(parse_from(&["linim", "--check", "--new"]).is_err());
    }

    #[test]
    fn check_conflicts_with_no_headers() {
        assert!(parse_from(&["linim", "--check", "--no-headers"]).is_err());
    }

    #[test]
    fn check_combines_with_license_override() {
        let a = parse_ok(&["linim", "--check", "--license", "MIT"]).unwrap();
        assert!(a.check);
        assert_eq!(a.license.as_deref(), Some("MIT"));
    }

    #[test]
    fn positional_path() {
        let a = parse_from(&["linim", "src"]).unwrap();
        assert_eq!(a.path, PathBuf::from("src"));
    }

    #[test]
    fn flag_and_path() {
        let a = parse_from(&["linim", "--new", "src"]).unwrap();
        assert!(a.new);
        assert_eq!(a.path, PathBuf::from("src"));
    }

    #[test]
    fn unknown_flag_errors() {
        assert!(parse_from(&["linim", "--unknown"]).is_err());
    }

    #[test]
    fn duplicate_flag_rejected() {
        // clap's default `SetTrue` action rejects repeated occurrences of a
        // bool flag with an `ArgumentConflict`. Documented behavior.
        assert!(parse_from(&["linim", "--new", "--new"]).is_err());
    }

    #[test]
    fn verbose_flag() {
        let a = parse_from(&["linim", "--verbose"]).unwrap();
        assert!(a.verbose);
    }

    #[test]
    fn version_flag() {
        use clap::CommandFactory;
        let cmd = Args::command();
        let version = cmd.render_version().to_string();
        assert!(version.contains(env!("CARGO_PKG_VERSION")), "{version}");
    }

    #[test]
    fn help_renders() {
        use clap::CommandFactory;
        let mut cmd = Args::command();
        let out = cmd.render_help();
        let text = out.to_string();
        assert!(text.contains("manage a project's license"));
        assert!(text.contains("--new"));
        assert!(text.contains("--no-headers"));
        assert!(text.contains("--license"));
        assert!(text.contains("--author"));
        assert!(text.contains("--year"));
        assert!(text.contains("--check"));
    }
}
