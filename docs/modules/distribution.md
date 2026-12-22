# Distribution, identity and consent

| Change | Start with | Test first |
|---|---|---|
| Saved option | [settings](../../src/app/settings.rs), [options](../../src/app/options.rs) | `cargo test --locked app::settings` |
| Display or routing | [displays](../../src/app/displays.rs), [message loop](../../src/app.rs) | `cargo test --locked app::displays` and `--test-displays` |
| Update policy | [feed and trust](../../src/updates.rs), [HTTP](../../src/http.rs) | `cargo test --locked updates::` and `cargo test --locked http::` |
| Support and confirmation | [release UI](../../src/app/release.rs), [geometry](../../src/submenu.rs), [catalog](../../src/i18n.rs), [local guides](../../src/app/preferences.rs) | `cargo test --locked app::release` |
| Setup and startup | [installer](../../installer/README.md), [startup](../../src/app/startup.rs) | `cargo test --locked login_quotes` and `scripts/package.ps1 -TestInstall` |

Keep update URLs, allowed origins, version checks and expected assets bound to this repository. The feed is untrusted. Require consent before downloading and again before launching. Use the installer ownership marker to distinguish installed and portable copies. Verify Windows trust, timestamp and the same publisher certificate on both files. Keep the Setup resource identity and numeric Windows version in sync with the packager. Retain a sharing lock on checked bytes through launch. Do not log URLs with query values. An expired reply cannot authorize another channel or a newly selected version.

A confirmation can process nested window messages. Enqueue a typed request from the controller. Consume it only after the outer message releases the App borrow. Recheck the target and current state before acting. Use an injected denial to exercise a nested close. Never launch external applications for tests.

Support data contains only version, platform, monitor count and scale, plus effective resource profile. Keep the local preview equal to the URL payload. No clipboard access, auto-submission or stored diagnostic report. Never include profile paths, connector details, hostnames, identifiers, session logs or actual sensor samples.

For release rights, private-feed limitations and manual recovery see [release policy](../releases.md).
