# Obsidiana · guide for a fresh session

Use English for commit subjects, commit bodies, the primary README, PRs and developer documentation. Keep the Portuguese README as a translation. Each commit subject must describe what changed and where. A version or issue number may add context, but never use it as the whole subject.

**Distribution** Create a GitHub Release only when distributing a new version of the app. Changes limited to repository rules, documentation, tests or CI get descriptive commits only. Do not bump the app version, create a tag or publish a release for them. Put the version in the tag and release title. Tag the exact tested build commit. Build stable releases from a clean, synchronized `main` after Windows CI passes on that commit. Only the owner publishes stable versions. Mark betas as prereleases. Follow the [release checklist](docs/releases.md) for approval, assets and verification.

Windows x64, native Rust. You can work from this checkout alone. No private notes, accounts or previous chats are prerequisites.

1. Read the single relevant row of [the map](docs/ai/PROJECT_MAP.md) and its linked module. Read [DESIGN](DESIGN.md) for UI changes.
2. Reproduce on a fixture. List the affected files, users of the shared function and failure cases. Keep scope narrow.
3. Fix the owner of the behavior. Add a regression test. Never weaken a gate, delete a failing test, change real hardware or use a real profile to make it pass.
4. [Validate](docs/ai/VALIDATION.md) locally. Review the diff. Report exact commands, pass/fail/skipped, privacy and resource impact, and a reversible next step.
5. Follow [CONTRIBUTING](CONTRIBUTING.md) for independent review, risk, human approval and publication rights.

**Invariants** Keep notification focus and click-through. Never acquire screen/window frames for effects. No elevated readers, drivers, silent installs, antivirus exceptions, unapproved network diagnostics, secrets or user data in fixtures. Preserve unknown or unreadable current settings. Keep stable IDs, existing login, optional components and the single-instance contract intact. Don’t launch the interactive app, enable hooks or touch system settings as a test.

**Useful commands** Run `cargo test --locked FILTER` before the full Windows suite. Use `cargo fmt --all -- --check` and `git diff --check`. A successful build cannot validate appearance. Work in a clean branch. If the environment lacks a prerequisite, document the exact limitation and continue the independent checks.

[Start here](docs/ai/START_HERE.md) · [Rules](docs/ai/RULES.md) · [Common mistakes](docs/ai/COMMON_MISTAKES.md) · [Decisions](docs/decisions/README.md)
