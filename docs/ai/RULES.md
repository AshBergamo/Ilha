# Rules at the boundaries

| Input | Invariant |
|---|---|
| Operating system | User-level process. No hidden elevation, service, input simulation or screen sampling. |
| Optional API | No result is valid. Show unavailable, stop unnecessary work, recover on demand. Never invent readings. |
| File on disk | Bound size, parse into typed values, respect aliases and consent. Write via a fresh temporary file and atomic replace. Fail safe if unreadable. |
| Event stream | Restrict type and size. Do not log prompts, notification text, names, URLs, paths or binary payloads. |
| Animation | Use monotonic time. Preserve input hit areas during transitions. Stop when settled. |
| Tests | Use synthetic input and isolated directories/desktops. Check focus and lifetime. Record exact environment and gaps. |
| Contribution | Classify before editing. No secret-bearing CI for untrusted code. Only the owner publishes stable releases. |

Follow [CONTRIBUTING](../../CONTRIBUTING.md). Document a new boundary in [decisions](../decisions/README.md).
