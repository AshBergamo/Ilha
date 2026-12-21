# Contributing to Obsidiana

Use **English** for commits, pull requests, code comments, the main README and primary documentation. Keep [Brazilian Portuguese](README.pt-BR.md) in sync when user instructions change. Translations and user-facing strings may be localized. Code may be written by people or with any AI tool. Disclose your method and retain the original authorship statement. Only contribute work you can distribute under this project's license.

Write commit subjects that explain what changed and where. A verb and a specific behavior make the history easy to scan. A version or issue number can add context, but it must never stand alone. For example, use `Fix missing battery alerts after a device reconnects` instead of `0.23.1` or `#42`.

Publish each distributed version through [GitHub Releases](https://github.com/AshBergamo/Ilha/releases). Use a version tag and a descriptive English release title, such as `Obsidiana v0.23.0-beta.1 — Windows installer and automatic integration detection`. Follow the [release checklist](docs/releases.md) before distributing packages. If a change only affects repository rules, documentation, tests or CI, submit a descriptive commit or pull request. Leave the app version, tags and releases unchanged.

1. Branch from the current default branch. Define the user problem, reproduce it on controlled input and identify the smallest affected module in [the map](docs/ai/PROJECT_MAP.md).
2. Review the [rules](docs/ai/RULES.md), classify your **highest** change risk and follow the [test ladder](docs/ai/VALIDATION.md).
3. Review the diff yourself. Ask an independent AI session to [review](docs/ai/REVIEW.md) the actual revision. Include concise findings and fixes in the [PR template](.github/pull_request_template.md). Never send private data or proprietary code to an unapproved service.
4. Re-run affected checks and review after changes. Attach reproducible, sanitized evidence. Never mark unavailable hardware as passing.

| Risk | Examples | Required evidence beyond formatting, Clippy, tests, build and independent review |
|---|---|---|
| Low | Docs, translation, localized alignment | Verify links or inspect before/after fixtures |
| Medium | Motion, UI controls, optional sources | Regression coverage, isolated UI or integration tests, cost if demand changes |
| High | Installer, updates, persistence, privacy, access, CI, governance, architecture | Failure and recovery paths, migration, dependency and privacy review, isolation, rollback and remaining gaps |

External contributions require human approval by the owner **or** an authorized maintainer. Both have equal review authority. Maintainers may merge their own work after the required checks and independent AI review. No contributor may skip required tests. An AI cannot grant merge or release authority. Maintainers may publish Betas. Only the owner may publish a stable version. See [enforcement and releases](docs/releases.md).

Repeat [maintenance trials](docs/ai/TRIALS.md) before the first Beta and after major architecture changes. If they fail, fix the structure and repeat in a clean session against the same criteria.
