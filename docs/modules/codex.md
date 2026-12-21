# Codex and downloads

[Package detection](../../src/codex.rs) resolves the registered Windows package and its bundled executable. A shell alias, past login or open browser tab does not imply the desktop integration is available. [Navigation](../../src/navigation.rs) projects that result onto saved stable IDs. Auto hides the absent Codex tab. Show and Hide override Auto. At least one tab stays reachable. Re-evaluate after installation while the panel is closed. [Panel](../../src/app/codex_panel.rs) fetches limits only on demand.

The [host](../../src/activity.rs) parses bounded hook and native messaging input. Never persist payloads or forward prompts, tool inputs, URLs or names. Preserve trusted third-party hook entries, check for concurrent edits, back up before replacing and leave trust decisions to the owner. An extension ID uses a public key. Do not ship a private key.

Run `cargo test --locked codex::`, `cargo test --locked navigation::` and `node integracoes/teste-navegador.cjs`. The optional connector scripts are user actions, not CI setup. Test them with an isolated path, never the actual Codex home.
