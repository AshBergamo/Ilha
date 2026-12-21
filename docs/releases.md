# Review and release policy

## Authority

The owner and authorized maintainers have equal authority to approve a third-party contribution. The contributor supplies independent AI review and reproducible tests. A human with review authority checks both before merging. Maintainers retain autonomy over their own changes after tests and an independent AI review. Severity and required evidence follow [CONTRIBUTING](../CONTRIBUTING.md).

- **Beta** The owner or a maintainer can publish `vX.Y.Z-beta.N` as a prerelease.
- **Stable** Only the owner can approve and publish `vX.Y.Z` as stable. A merge is never a release.
- Use English for documentation, reviews, release notes and commits. Keep the Portuguese user guide current.

## Repository controls

The Windows workflow runs with read-only repository access. It neither requests publishing secrets nor creates releases. Reviews must inspect changes to the workflow and to tests themselves. Never use `pull_request_target` to execute a contribution. A checkbox cannot verify review independence.

Before inviting contributors, configure [GitHub rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets) for the default branch and release tags. Require successful Windows checks. Require PR review for outside changes, allowing only the designated maintainer role to bypass the extra approval on its own work. Keep the test gate separate with no routine bypass. For stable tags restrict creation to the owner. Use a narrower prerelease naming rule for beta publishers, prohibit tag rewrites, keep signing credentials outside PR jobs and test all roles with a disposable repository. Written policy and CI alone cannot enforce release permissions. Actual controls depend on the repository plan and role assignments.

## Candidate checklist

1. Verify the proposed commit, read its independent review, repeat the [maintenance trials](ai/TRIALS.md) when due and record hardware gaps in the [validation matrix](validation.md).
2. Build a clean Windows checkout using [the packaging instructions](../installer/README.md). Check the license list and optional PresentMon digest. Verify that no developer paths, profile files, raw personal data or local signing material enter the artifacts.
3. Run install, update, repair, sign-in, removal and rollback on disposable accounts. Include users without Codex or monitoring tools. Verify that connectors can be removed before changing directories. Save a private profile backup.
4. Public signing is a separate release step. A release process must sign the inner application **before** packaging and then sign Setup with the same trusted certificate. Verify both, timestamp the signatures and regenerate checksums after all signing. Plan certificate renewal as an explicit manual transition. Never put a key or a certificate password in this checkout.
5. Archive the exact corresponding source including Cargo.lock, build scripts and notices, for example `git archive --format=zip --prefix=Obsidiana/ -o ../Obsidiana-source.zip HEAD`. Distribute that archive alongside the exact binaries and their checksums. Verify downloads against an independently trusted digest.
6. A human with the required role publishes on [Releases](https://github.com/AshBergamo/Ilha/releases) after review. For stable, resolve the [platform gates](validation.md), verify both channels against the signed feed and record any remaining unsupported configurations. Keep the previous installer for recovery.

## What the app accepts

[GitHub release metadata](https://docs.github.com/en/rest/releases/releases) is queried at startup and up to once per day in a running session, plus manual checks. Stable uses the latest regular release. Beta considers the first 30 releases and accepts newer regular versions as well as preview builds. Off stops new checks. Switching channels discards stale work. An in-flight HTTP request may finish or time out. A private feed can return unavailable without authentication.

[The updater](../src/updates.rs) expects an exact `Obsidiana-X.Y.Z[-beta.N]-x64-Setup.exe` name, the matching `v` tag and prerelease flag, a GitHub-supplied SHA-256 digest and an asset up to 32 MiB. The fourth version component reserves 65535 for stable. The manifest in a local package is for human comparison. The app constructs its own download path. It accepts a bounded redirect to the permitted GitHub asset host. No repository token is used.

An unsigned application cannot authorize a download. After consent the app verifies size, digest, Windows trust with revocation checks, exact leaf certificate and file version. The file stays read-locked through launch. A second explicit confirmation starts Setup and requests shutdown. Rejected and abandoned downloads are cleaned up on a best-effort basis. An installer already started may remain in the profile. Failed validation keeps the running version. If a user cancels Setup after launch, reopen the prior copy. See [manual recovery](../installer/README.md).
