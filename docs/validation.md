# Windows validation

## 1.0.0 · unsigned Windows x64 packages

Use the [Windows checks](../.github/workflows/windows.yml) for the exact commit and follow the [release checklist](releases.md). An isolated Setup test covers folder ownership, installation, repair and removal. It does not exercise the real user’s startup entry. Verify the [packaged updater](ai/VALIDATION.md#check-the-packaged-updater) with `OBSID_SIGNATURE=unsigned`. A newer version must offer a link to GitHub, with no in-app installer action.

Keep the [remaining platform checks](#before-a-public-or-stable-release) separate from CI. The measurements below belong to the earlier beta.

## Historical results · 0.23.0-beta.1

Local validation on Windows 11 Pro x64 build 26300, Intel Core i3-10105F (8 logical processors), NVIDIA GeForce RTX 5060, one enumerated display. Tools included Rust and Cargo 1.100.1 MSVC, PowerShell 7.7.0, Node 26.13.1, Git 2.56.1, Windows SDK and Inno Setup 6. The original local installation remained in use. No active desktop screenshot, video, mouse or keyboard automation, permission change, startup change or connector activation was required.

## Results

| Check | Evidence | Result |
|---|---|---|
| Original 0.22.1 source | Cargo unit and integration tests before migration | Pass, 138 passed and 5 ignored |
| Candidate | [Windows checks](../scripts/check.ps1) with locked dependencies, formatting, Clippy on all targets and features, release build | Pass, 151 passed and 5 ignored |
| Opt-in renderer tests | Separate release runs of `diagnostics::review::replay` and `diagnostics::measure_panels` | Pass, 2 of the 5 ignored cases |
| Three other ignored tests | Physical peripheral discovery, rediscovery and alias storage, timed thermal worker | Untested in this distribution run |
| Browser and Codex connectors | Node mock plus PowerShell fixtures for foreign ownership, dry run, backup, malformed data, repeat registration and removal | Pass with simulated registry and temporary files |
| Codex presence | Standalone probe using the candidate’s package detection function | Pass on this account. Detected the registered executable without starting a task or reading account limits |
| Absent Codex, reappearance and fallback | Injected presence, tab visibility and order, hit regions and UI Automation at 150% | Pass with synthetic presence. An actual PC without Codex is pending |
| Installer | Inno test variant rejected a foreign folder, installed all staged files, repaired a damaged guide and removed owned files, retaining an unrelated marker | Pass in an isolated directory |
| Portable package | Verified SHA-256, extracted ZIP and compared the versioned executable with the staged static x64 build | Pass |
| Placement, focus and mirrors | Real Win32 windows on an isolated desktop, simulated bounds including negative coordinates and mixed DPI, alert return, hidden edge, failed secondary surface | Pass in isolation. Two physical monitors were unavailable |
| Interaction and animation | Seven tabs with simulated media and sensors, 0/52/100 audio, drag, wheel, mute, reduced motion, interrupted transitions, edge reveal, background focus and click-through | Pass in the isolated scenarios |
| Localization | 13 native layouts × 4 DPI settings × 2 languages. Reviewed samples and compared the four README images with the packaged renderer. Checked 504 literal label lookups | Pass for the checked paths. No claim of exhaustive translation or visual approval |
| Updates and support | Synthetic release metadata, versions, bad signatures and digests, HTTPS destinations, abandoned files, four-field issue draft, protected profile and a nested close during a simulated prompt | Pass for offline tests. The positive signed path and live submissions are pending |
| Maintenance | Two rounds with separate GPT-6.2 Sol and GPT-6.1 Terra sessions and independent review | Pass for the [four controlled exercises](ai/TRIALS.md) |
| CI configuration | actionlint 1.7.12 on the workflow, PowerShell parser on scripts and workflow blocks | Pass locally. Hosted execution is a separate check |

The ten successful packaged invocations used `--diagnostico-janela`, `--test-displays`, `--diagnostico-menus`, `--diagnostico-atividades`, `--previews-portabilidade-en DIR`, `--previews-portabilidade DIR`, `--diagnostico-integrado`, `--diagnostico-barrinhas`, `--diagnostico-contagem` and `--diagnostico-borda`. Supply a different empty folder for each export. See the [validation guide](ai/VALIDATION.md).

The renderer replay produced 1,010 numeric observations across the tab and audio scenarios. Progress stayed in [0, 1] and the tab indicator never inverted its bounds. Inspection covered representative frames. This check does not establish live frame pacing. The isolated notice recorded 172 paints after the initial 300 ms, a median interval of 15.51 ms, p95 of 16.25 ms and maximum of 31.63 ms. Fullscreen was induced in the fixture. A controlled alert returned to its hidden edge after 3.24 s.

## Resource measurements

Run `pwsh -File scripts/measure.ps1 -Executable PATH -Rounds 3` against a trusted candidate with the idle diagnostic flags. The script rotates the order each round. It creates a fresh diagnostic process for each active state. After an initial 1.8 s, the two counter samples are about 7 s apart. Memory is sampled at the end of the interval. Closed means **the test process is absent**. The original personal copy stayed open throughout.

System CPU uses [raw Windows processor counters](https://learn.microsoft.com/en-us/windows/win32/wmisdk/monitoring-performance-data). App CPU uses the change in process time normalized to all eight logical processors. GPU values represent the largest observed per-engine time fraction among matching entries present at both endpoints. No change in GPU counters on an isolated desktop cannot establish zero cost on a composited display.

The diagnostic window uses ordinary audio, radio, media and connectivity observers, with a temporary in-memory configuration. It excludes tray startup, automatic release checks, normal foreground tracking, the account’s connectors, notification subscriptions, pinned performance monitoring and the normal one-second shell timer. It is useful for a surface comparison only.

### Three-round comparison

The controlled run used the 0.22.1 release from its verified local archive and the 0.23.0-beta.1 portable executable. The versions ran sequentially. Each row below shows the median, with working-set ranges in parentheses. Times spanned 7.04–7.09 seconds per sample.

| State | 0.22.1 working set, MiB | Beta working set, MiB | Private MiB, old → beta | Whole-machine CPU, old → beta |
|---|---:|---:|---:|---:|
| Test process closed | — | — | — | 14.14% → 11.67% |
| Compact | 33.17 (33.16–33.28) | 33.50 (33.36–33.60) | 9.39 → 9.26 | 5.62% → 11.60% |
| Open | 37.64 (37.54–37.74) | 38.00 (37.83–38.18) | 16.80 → 16.40 | 6.21% → 11.94% |
| Hidden | 29.81 (29.80–29.82) | 30.24 (30.20–30.25) | 6.88 → 6.99 | 13.11% → 8.75% |

The observed median resident increase was 0.33–0.43 MiB. Process CPU timers showed no detectable increase within the short intervals for either version. Matching GPU counters for both test processes and DWM also showed no detectable change. Overall CPU ranged from 4.66% to 28.71% across all 24 samples. That background variation prevents attribution of system-wide CPU differences to Obsidiana. These results cannot establish zero CPU or GPU cost.

At 96 DPI the separate release drawing test warmed up for 20 frames then timed 240 draws per fixture. The eight fixtures had median draw times of 0.713–1.175 ms and p95 of 0.915–1.535 ms. This excludes game frame times, input latency and visible composition.

## Before a public or stable release

- Test normal Setup with a new standard account on Windows 10 and Windows 11 x64. Include a machine without development tools, Codex or optional monitors. Verify startup on/off, earlier installs, sign-in, uninstall registration, conflicting entries, cancellation, repair and downgrade using disposable profiles.
- Verify supported computers with Intel and AMD CPUs, NVIDIA, AMD and integrated graphics. Exercise missing, removed and reconnected audio, Bluetooth, HID and battery devices.
- Compare real high-DPI monitors, vertical and ultrawide layouts, hot-plug, focus changes, sleep and resume. Verify the keyboard shortcut, maximized windows, F11 and a borderless game. Record any restrictions on exclusive fullscreen.
- Test real Spotify alongside a browser session, OS alerts and permission revocation, optional hooks and browser downloads, calendar, forecast and manual updates. Test signed upgrades before offering in-app installation in a future release. Review support consent without exposing personal data.
- Repeat on an interactive test PC with the candidate closed, compact, open, hidden, pinned and animating. Keep the same scene and power settings. Record CPU, RAM, GPU, DWM, frame times, 1% lows, notebook power and extended idle stability. The current tests cannot set a game performance budget.
- Complete the [release checklist](releases.md) and check active host rules before granting publication access.
