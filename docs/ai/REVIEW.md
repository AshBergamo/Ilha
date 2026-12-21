# Independent review prompt

Use a new session with the proposed diff, the issue and this checkout. Do not provide the implementing agent’s chat.

> Read AGENTS.md. Identify the contracts and risk of this diff. Check both happy and negative paths, untrusted inputs, accessibility, identity, resource demand, privacy, migration and rollback. Reproduce relevant safe tests independently. Locate a concrete failure mode before recommending a change. Report findings in priority order with path, reproduction, impact, smallest fix and proposed regression test. If there are none, identify residual risk. Explicitly classify tested, inspected and pending. Do not change code, operating system settings or remote state.

Record the reviewer (tool and model), revision, scope, commands, results, unresolved risks and actions taken. A checkbox does not prove an independent review. A maintainer checks the evidence.
