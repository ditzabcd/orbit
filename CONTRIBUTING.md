# Contributing

Describe the command, expected result, host OS, Android API and Platform Tools version. Replace device identifiers, pairing codes, local paths and personal files with synthetic examples.

Use `main` as the base for pull requests. Keep device operations in the shared core. Add deterministic regression cases to the Rust tests or `ci/check.py`. GitHub Actions runs formatting, Clippy with warnings denied, locked tests and release builds on native runners. Use the manual Bootstrap workflow for dependency changes and review its lockfile artifact before committing it.

For a release, check the Linux job, formatting and render artifacts, then push an annotated `vX.Y.Z` tag matching `Cargo.toml` from the tested commit. Use a maintainer push so the tag triggers CI. Never move a published tag.

If publication stopped before creating a release, run CI manually on `main` with the existing `release_tag`. This rebuilds and tests the tagged source, checks the remote tag against the build commit and publishes both files. Leave the input empty for a regular test run.
