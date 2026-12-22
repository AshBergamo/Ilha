# Review and release policy

## Authority

The owner and authorized maintainers have equal authority to approve a third-party contribution. The contributor supplies independent AI review and reproducible tests. A human with review authority checks both before merging. Maintainers retain autonomy over their own changes after tests and an independent AI review. Severity and required evidence follow [CONTRIBUTING](../CONTRIBUTING.md).

- **Beta** The owner or a maintainer can publish `vX.Y.Z-beta.N` as a prerelease.
- **Candidate** Keep `vX.Y.Z-rc.N` local until distribution is authorized. If released, mark it as a prerelease.
- **Stable** Build and publish stable releases from `main`. Only the owner can approve and publish `vX.Y.Z` as stable. A merge is never a release.
- Use English for documentation, reviews, release notes and commits. Keep the Portuguese user guide current.

## Where versions belong

Use one [GitHub Release](https://github.com/AshBergamo/Ilha/releases) per new app version selected for distribution. A change limited to contributor rules, documentation, tests or CI must never trigger a version bump, tag or release. For example, updating AGENTS.md after a beta leaves the published tag and its assets untouched. Commit subjects explain what changed and where. Keep local builds and binaries out of Git. A version bump, branch push or tag alone does not complete a release.

- Match the version in Cargo.toml, Cargo.lock, the package names, the tag and the release title. Prefix the tag with `v`. Include the version and a short description in the English title.
- Point the tag at the exact tested source commit. Never move a published tag or replace its files. Ship corrections under a new version.
- In the English release notes, include changes, installation and recovery instructions, signing status, test evidence and known limitations. Keep the existing repository visibility.

## Repository controls

The Windows workflow runs with read-only repository access. It neither requests publishing secrets nor creates releases. Reviews must inspect changes to the workflow and to tests themselves. Never use `pull_request_target` to execute a contribution. A checkbox cannot verify review independence.

Before inviting contributors, configure [GitHub rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets) for the default branch and release tags. Require successful Windows checks. Require PR review for outside changes, allowing only the designated maintainer role to bypass the extra approval on its own work. Keep the test gate separate with no routine bypass. For stable tags restrict creation to the owner. Use a narrower prerelease naming rule for beta publishers, prohibit tag rewrites, keep signing credentials outside PR jobs and test all roles with a disposable repository. Written policy and CI alone cannot enforce release permissions. Actual controls depend on the repository plan and role assignments.

## Candidate checklist

For a stable release, merge the reviewed changes first. Fetch `origin/main`, fast-forward a clean local `main` and verify that `HEAD` equals `origin/main`. Record the full commit ID and confirm that Windows CI passed on that exact commit. Run the checks and build the installer, portable ZIP, source archive and checksums from this checkout. Do not reuse PR artifacts even when the source trees match.

For stable publication, fetch again and compare `origin/main` with the recorded commit ID. If it has advanced, keep the release in draft and repeat the checks and packaging on the new tip. After owner approval, create any new stable tag at the full recorded `main` commit ID. Select that tag in the release form. Before publishing, verify that both the remote tag and `origin/main` resolve to the recorded commit. Stop on any mismatch and leave existing tags untouched.

1. Verify the proposed commit, read its independent review, repeat the [maintenance trials](ai/TRIALS.md) when due and record hardware gaps in the [validation matrix](validation.md).
2. Build a clean Windows checkout using [the packaging instructions](../installer/README.md). Check the license list and optional PresentMon digest. Verify that no developer paths, profile files, raw personal data or local signing material enter the artifacts.
3. Run install, update, repair, sign-in, removal and rollback on disposable accounts. Include users without Codex or monitoring tools. Verify that connectors can be removed before changing directories. Save a private profile backup.
4. The owner chose unsigned packages for 1.0.0. Disclose this before installation in both READMEs, the installer guide and release notes. Check that Setup and the app are unsigned, verify the hashes and test the manual update path. Keep Windows protections and the updater’s trust checks intact. For other public versions, follow the signing policy below.
5. Archive the exact corresponding source including Cargo.lock, build scripts and notices. In the following example, replace `TESTED_COMMIT_SHA` with the full commit ID from the verified build record and `VERSION` with the Cargo version without its leading `v`. Use a fresh output path. Verify the downloaded archive against an independently trusted digest.

   ```powershell
   git archive --format=zip --prefix=Obsidiana-VERSION/ -o ../Obsidiana-VERSION-Source.zip TESTED_COMMIT_SHA
   ```
6. Prepare a draft on GitHub with the correct channel. Attach the x64 installer, portable ZIP, corresponding source ZIP and SHA-256 manifest. Check the four names, sizes and GitHub digests against the reviewed local files. Leave the release in draft if anything is missing or differs.
7. A human with the required role publishes after review. Mark betas as prereleases and keep them out of the stable channel. For stable, resolve the [platform gates](validation.md). Verify both GitHub release channels and the update path for this package. Record any unsupported configurations. Keep the previous installer for recovery.
8. Verify the published tag resolves to the tested commit, confirm the prerelease flag and compare all four downloads with the originals. Link the verified release from [the changelog](../CHANGELOG.md) and update both READMEs when the recommended download changes.

## Code signing policy

Build from a reviewed, clean revision. The owner authorized unsigned packaging for 1.0.0. This decision does not authorize publication. Windows may warn about the publisher or block execution. SHA-256 verifies file integrity against a trusted digest. It cannot establish publisher identity. The update checker can link to the release page. Installation stays manual, including the first upgrade to a signed version.

For subsequent public versions, sign the app before packaging, then sign Setup with the same trusted certificate. Follow the [signing procedure](../installer/README.md#sign-a-release), verify both signatures and timestamps, and regenerate checksums after signing. Keep the signing key outside the checkout and PR builds. Certificate changes require a manual upgrade.

## What the app accepts

[GitHub release metadata](https://docs.github.com/en/rest/releases/releases) is checked on startup and then every 24 hours while running, plus manual checks. An unavailable response or invalid payload schedules the next check in one hour. Stable uses the latest regular release. On a 404 it checks whether the public list is reachable, without promoting a preview or installing from the fallback. A second 404 means the channel is inaccessible. Beta considers the first 30 releases, including stable versions, betas and RCs. Off stops new checks. Switching channels discards the current offer and pending responses. An in-flight request can finish or time out. The same offer is announced once until the channel or session changes.

[The updater](../src/updates.rs) expects an exact `Obsidiana-X.Y.Z[-beta.N|-rc.N]-x64-Setup.exe` name, the matching `v` tag and prerelease flag, a GitHub-supplied SHA-256 digest and an asset up to 32 MiB. The fourth Windows component uses 0–32767 for beta.N, 32767 + N for rc.1 through rc.32767 and 65535 for stable. The manifest in a local package is for human comparison. The app constructs its own download path. It accepts a bounded redirect to the permitted GitHub asset host. No repository token is used.

Only a marked installation with a trusted timestamped app can offer an in-app download. Other copies show the exact GitHub release link. After consent the app verifies size, digest, Windows trust with revocation checks, a countersignature, the same leaf certificate, Obsidiana Setup identity and file version. The file stays read-locked through launch. A second explicit confirmation starts Setup and requests shutdown. Rejected and abandoned downloads are cleaned up on a best-effort basis. An installer already started may remain in the profile. Failed validation keeps the running version. If a user cancels Setup after launch, reopen the prior copy. See [manual recovery](../installer/README.md).
