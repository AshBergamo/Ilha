# Reporting a security concern

Use the repository's **Security → Report a vulnerability** option when available. Otherwise request a private contact from the owner without posting reproduction details. Do not put credentials, account data, logs, hardware identifiers, private messages or desktop captures in a public issue. The default branch and current release candidates are the review targets before 1.0.

Keep the app unprivileged. Never disable endpoint protection, bypass an alert or create exclusions to run a build. Preserve the detection name and package hash locally if a tool flags it. Stop using that package and contact the maintainer. A checksum alone cannot establish publisher identity.

Review installer file ownership, startup and cleanup paths, external download origins, update confirmation and signature validation, bounded input, diagnostic redaction, permissions and rollback for every release. A pull request from a fork must receive no secrets or write token. Always review changes to validation itself.
