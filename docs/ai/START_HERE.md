# One change in a fresh checkout

1. Identify the user-visible behavior, the affected versions and what must stay the same.
2. Use [PROJECT_MAP](PROJECT_MAP.md) to locate one owner and a small test. Search the identifier and its tests before editing. Read [the decision log](../decisions/README.md) when changing a boundary.
3. Run the smallest safe reproduction. Confirm it fails for the expected reason. Fix the cause and rerun. Then run the [Windows checks](VALIDATION.md).
4. Inspect the diff, including new files. Hand off the affected behavior, reason, exact evidence, remaining risk and next test. Update the relevant short page for any contract change.

Use the [review prompt](REVIEW.md) in a separate session. Submit the [PR form](../../.github/pull_request_template.md). No hidden knowledge or particular AI vendor is required. For a Portuguese introduction see [Leia-me](../../README.pt-BR.md).

### Examples

- **New setting** Add a typed default, strict parse/encode pair and round-trip tests to [settings](../../src/app/settings.rs). Preserve the prior serialized default. Check newer files before falling back. Test an interrupted write in a temporary profile. Add the command, row, accessible label and translation together.
- **New tab** Append a stable ID to [Tab](../../src/model.rs). Update persisted order migration, [layout](../../src/navigation.rs), marker slots, hit tests, painting, UI Automation and menu rows. Test removed devices, hidden/reordered states and rapid reversals. Avoid storing visual positions as IDs.
- **Integration** Start with one pure adapter and a fake response. Distinguish missing, disabled and temporarily unavailable. Keep OS work bounded outside painting. Add a native status and guide, failure test and uninstall instructions. Ask before any setup that changes a machine.
