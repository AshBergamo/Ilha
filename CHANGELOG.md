# Changelog

## 1.0.0-rc.2 · unreleased Windows candidate

- Use the Onyx icon for the application, notification area, version rows in Updates and Diagnostics, and Setup. Include small sizes for display scaling and a larger image for Explorer.

## 1.0.0-rc.1 · unreleased Windows candidate

- Order release candidates after betas and before the stable release in both Windows version resources and update checks.
- Distinguish an inaccessible feed from a channel without a release. Retry a failed check after an hour. Avoid repeating an unchanged offer during a session on the same channel.
- Direct portable and unverified copies to a manual update. Recheck the selected channel on confirmation and verify the signed installer identity, timestamp and exact version.
- Add optional Windows SDK signing for the app and Inno Setup. The local unsigned test build cannot authorize an in-app install. No signing provider has been enrolled.

## [v0.23.0-beta.1](https://github.com/AshBergamo/Ilha/releases/tag/v0.23.0-beta.1) · 2026-12-21 · prerelease

First Windows x64 prerelease based on the 0.22.1 application. The release includes the unsigned installer, portable package, corresponding source archive and SHA-256 manifest.

- Add a standard-user Windows x64 installer, a portable package, explicit file manifest, checksum generation and a repair/removal fixture.
- Detect the Codex desktop package, offer per-tab visibility and preserve custom order. Surface optional connectors in Settings with local setup guides.
- Add English and Brazilian Portuguese interface selection, independent display and alert routing, and automatic or manual resource profiles.
- Read earlier settings, write v14 separately and protect unreadable current profiles. Keep the existing login command namespace, mutex and connector identity.
- Add GitHub release checks with separate confirmation steps and signer verification. Offer a local diagnostic summary with manual review before sharing.
- Add a Windows validation workflow, contributor guides, independent review and maintenance trials. Standardize on English for repository documentation and commits.
- Keep desktop capture, privileged temperature readers, third-party accounts and personal settings out of the distribution.

See [test results and gaps](docs/validation.md), [installation and recovery](installer/README.md) and [release policy](docs/releases.md).
