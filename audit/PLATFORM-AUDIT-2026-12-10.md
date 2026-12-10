# Kestrel platform audit

Remediation follow-up: [changes and verification from 11 December](REMEDIATION-2026-12-11.md). The findings below preserve the original audit evidence.

Date: 10 December 2026 (Asia/Calcutta)  
Repository: `RajmaPlAyZ/Kestrel`  
Commit: `bc892416f2b320f8e03f6568451051a2ead34971`, including the existing uncommitted changes to `build.rs` and `src/main.rs`  
Application: `kestrel-native 0.4.0-alpha.1`; bundled runtime source: Herdr `0.9.5`

## Assessment

Release readiness is **not established**. The local tests pass with an isolated Windows profile, but lint and formatting gates fail. The embedded runtime has known dependency advisories, and the build can silently ship a disabled runtime or reuse an outdated binary. Address the release blockers below before distributing a production build.

This is a local source, dependency, test, and build audit. It is **not a completed Strix penetration test** and does not establish that every defect has been found. Three attempts to list the matching Strix repository returned `Authentication for Strix was requested and accepted. Retry this tool call now.` No repository IDs or scan IDs were returned; no Strix scan was launched. Reconnect Strix and rerun a source/desktop assessment against the intended repository and commit to complete that coverage.

No production URL, installed production package, signing configuration, crash telemetry, or production logs were supplied. The checked-in `run-stderr.txt` contains a normal start and exit, not a crash. Findings below distinguish verified failures, dependency advisories, source-confirmed behavior, and risks that still require runtime reproduction. Application source was not modified.

## Security vulnerabilities and dependency findings

Both Cargo lockfiles were checked against RustSec database commit `b6bd079d7ce4e1ea314929f0f34728f9a4bef488` (database updated 10 December 2026). The first scan fetched this snapshot; the Herdr scan reused it with `--no-fetch`. Scans include all lockfile platforms; inclusion does not prove Windows runtime reachability. RustSec classifications are preserved: informational unsoundness warnings are not counted as vulnerability-list findings.

### S1 — High remediation priority: vulnerable JSON dependency in Herdr

**Evidence:** `herdr/Cargo.lock` resolves `serde_json 1.0.151`; `herdr-dependencies.json` reports three security advisories. Update Herdr's lockfile to `serde_json >=1.0.157`, rebuild the embedded executable, and rerun the audit and protocol tests.

| Advisory | Reported issue | Patched version | App-specific confidence |
| --- | --- | --- | --- |
| [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html) | RawValue deserialization from a map can skip JSON validation | >=1.0.157 | Affected version confirmed; affected RawValue conversion path not established |
| [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) | Crafted Value input can bypass nesting protection and overflow the stack | >=1.0.157 | Affected version confirmed; malicious-input path and feature activation need validation |
| [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html) | Boolean map-key deserialization can produce invalid UTF-8 and undefined behavior | >=1.0.156 | Affected version confirmed; boolean-key deserialization path not established |

Herdr parses JSON in its transport and command code, for example `herdr/src/server/client_transport.rs:98` and `herdr/src/server/client_commands.rs:80`. These are review entry points, not proof that the advisory-specific conditions hold. Existing Windows pipe security descriptors and framing/queue limits were observed; this audit did not demonstrate remote unauthenticated exploitation.

### S2 — Medium remediation priority: memory and I/O safety warnings

| Lockfile | Package | Advisory | Patched requirement reported by RustSec |
| --- | --- | --- | --- |
| Kestrel | lru 0.16.4 | [RUSTSEC-2026-0253](https://rustsec.org/advisories/RUSTSEC-2026-0253.html) | >=0.18.2 |
| Herdr | anyhow 1.0.102 | [RUSTSEC-2026-0190](https://rustsec.org/advisories/RUSTSEC-2026-0190.html) | >=1.0.103 |
| Herdr | lru 0.16.3 | RUSTSEC-2026-0253 | >=0.18.2 |
| Herdr | rand 0.8.5 | [RUSTSEC-2026-0097](https://rustsec.org/advisories/RUSTSEC-2026-0097.html) | >=0.8.6 on the 0.8 branch |
| Herdr | rustix 1.1.4 | [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html) | >=1.1.6 |
| Herdr | tokio 1.50.0 | [RUSTSEC-2026-0386](https://rustsec.org/advisories/RUSTSEC-2026-0386.html) | >=1.51.6 and <1.52.0, or >=1.53.3 |

Kestrel's `lru` dependency comes through `cryoglyph -> iced_wgpu -> iced_renderer -> iced`; see `dependency-paths.log`. The advisory requires a panicking key destructor during pop, caught unwinding, and subsequent cache use. That trigger was not demonstrated in Kestrel. Herdr's tokio warning concerns Unix AsyncFd and the rustix warning concerns extended-attribute buffer operations; do not label those confirmed Windows exploits. Anyhow and rand also require particular API/feature combinations. Upgrade compatible upstream dependencies and validate exact target features before assigning exploit severity. Do not force an incompatible transitive version through an untested patch.

**Audit-gate issue:** ordinary `cargo audit` returned success for the top-level lockfile despite its `lru` unsoundness warning. Use `cargo audit --deny unsound` for both lockfiles and explicitly review maintenance notices.

### S3 — Low priority: unmaintained dependencies

Top-level lockfile: bincode 1.3.3, paste 1.0.15, rustybuzz 0.20.1, ttf-parser 0.25.1, yaml-rust 0.4.5, zbus_names 4.3.5, zvariant 5.15.1, zvariant_derive 5.15.1.

Herdr lockfile: bincode 2.0.1, zbus_names 4.3.4, zvariant 5.15.0, zvariant_derive 5.15.0.

These are maintenance warnings, not evidence that each package is exploitable. Some are platform-specific. Plan upstream upgrades; preserve Herdr's frozen protocol compatibility when replacing serialization libraries. Full advisory IDs and package metadata are in the JSON evidence files.

## Current errors

### E1 — Verified: strict Clippy fails

Command: `cargo clippy --locked --offline --all-targets -- -D warnings`.

Two `clippy::needless_borrow` errors occur at `build.rs:34` and `build.rs:47`, both passing `&exe_name` where `exe_name` is already a string reference. Pass `exe_name` directly. The build-script failure prevents this run from establishing whether later application Clippy errors exist. See `clippy.log`.

### E2 — Verified: formatting check fails

Command: `cargo fmt --all -- --check`.

Differences were reported at `src/main.rs:2085` and in the runtime installation test around `src/runtime.rs:369`. Run formatting after preserving/reviewing the existing working changes. See `format.log`.

### E3 — Environment-related test failures resolved by isolation

The initial test run compiled and passed 18/20 tests. `runtime::install_tests::install_survives_a_locked_runtime_copy` and `tests::runtime_installs_from_the_embedded_binary` failed with Windows error 5 while writing outside the permitted workspace. With `LOCALAPPDATA` and `USERPROFILE` redirected to `audit/test-profile`, and the original Cargo/Rustup homes retained, **20/20 tests passed**. These are not confirmed application defects.

The first isolation attempt changed USERPROFILE without preserving toolchain homes and failed to resolve Cargo's default toolchain. That harness error was corrected before the passing run. See `test.log` and `test-isolated.log`.

## Production build and packaging risks

### B1 — High: successful build can contain a nonfunctional runtime

**Source-confirmed:** `build.rs:76` onward writes a placeholder and sets `KESTREL_RUNTIME_STUB=1` after runtime discovery/build failure. `src/main.rs:3722` then rejects runtime use. The installation test at `src/main.rs:4029` returns early for the placeholder and still appears as a passing test.

**Trigger:** clean build machine with a missing/broken Herdr or Zig toolchain, dependency resolution failure, or unavailable runtime binary. **Impact:** a green Kestrel build can ship with its central runtime feature disabled. This branch was reviewed in source, not forced during the release build.

**Fix:** release builds must fail when the real runtime is unavailable. Make preview stubs an explicit opt-in, assert a valid embedded executable in release verification, and launch a real runtime session in a smoke test. Acceptance: deliberately break the runtime build in an isolated checkout and require the release job to fail.

### B2 — High: stale/debug runtime can be embedded into a release

**Verified in the release build:** `build.rs:114` checks existing `herdr/target/release/herdr.exe`, then `debug/herdr.exe`, before rebuilding, regardless of source freshness or requested profile. `cargo build --release --locked --offline` succeeded in 5m 04s. Its build-script output selected `herdr/target/debug/herdr.exe` with `KESTREL_RUNTIME_STUB=0`. The staged embedded bytes and debug executable have the same SHA-256: `1DDD9519CA3314D167EC81E024D9A010FADE324F2BCD879F02A1E8006B17952F`. See `artifact-hashes.txt` and `release.log`. Stale-source bypass is additionally established by the selection logic; a deliberately stale binary was not manufactured.

**Impact:** source fixes and dependency upgrades may never reach the executable distributed inside Kestrel. A release can include a debug runtime. Lockfile results describe the source dependency set; the exact prebuilt executable's dependencies are not attested.

**Fix:** build the runtime explicitly for the release from the selected source revision, record its hash/version/commit and SBOM, and embed only that artifact. Reject debug binaries for release. Acceptance: a source/dependency change must change the embedded artifact; stale prebuilt files must not bypass compilation.

### B3 — Medium: nested build is not reproducibly locked

**Source-confirmed:** `build.rs:141` constructs `cargo build --manifest-path ... --target-dir ...` without `--locked`. The outer `cargo build --locked` does not add the flag to a child process. It also does not explicitly forward a target triple. The build executable's host-side cfg chooses the runtime filename.

**Impact:** dependency resolution can drift on a clean machine, and cross-compilation can select an unsuitable host artifact. The automatic Zig download is hardcoded to Windows x86_64.

**Fix:** move runtime compilation into an explicit pipeline step with `--locked`, a pinned toolchain, and matching target/profile. Document Windows x64 support until other targets are tested. Revalidate cached toolchain artifacts as well as fresh downloads.

### B4 — Medium: missing top-level release verification

No top-level `.github/workflows` pipeline was found. The workflows inside `herdr/.github/workflows` are nested source files and do not themselves run as Kestrel repository workflows. Root README build instructions still describe an external `../herdr` default, while current `build.rs` uses the vendored checkout and automatic fallback.

**Fix:** add Kestrel CI for formatting, strict Clippy, isolated tests, both dependency audits, a fresh Windows release build, and a packaged runtime launch. Update the README to match actual toolchain/runtime behavior. Check signing, installer upgrade/uninstall, redistributables/ConPTY needs, and license notices on a clean Windows machine. Those packaging properties were not validated here.

## Runtime reliability, data safety, and improvements

### R1 — Medium: helper processes have no enforced deadline

`RuntimeClient::request` (`src/runtime.rs:406`), Git status (`src/git.rs:19`), clone (`src/project_files.rs:67`), ESLint (`src/diagnostics.rs:149`), and agent version/installation helpers wait on processes without a deadline. `wait_until_ready` bounds retries but each request can block indefinitely. A hung helper can leave polling or an operation stuck; output collection can also grow without a bound.

**Fix:** add per-operation deadlines, cancellation and process-tree cleanup, bounded output, and a retryable UI error. Test with a controlled helper that never exits. This is a source-confirmed missing safeguard; no production hang was observed.

### R2 — Medium: workspace snapshots have no aggregate memory budget

`src/changes.rs:14` limits bytes per file to 2 MiB, but `scan` retains data for every eligible file and the baseline remains resident. A repository with 10,000 distinct 1 MiB files can therefore require roughly 10 GiB for baseline content alone, before editor/UI overhead and changed snapshots. Git command output and the non-Git recursive walk are also collected without a global count limit.

**Fix:** enforce total bytes/files, prioritize visible changes, retain hashes and disk-backed baseline data, and show partial coverage when the budget is reached. Cache canonical root once per scan. The memory estimate is analytical; a large-repository benchmark was not run.

### R3 — Medium: conflict checks still have a race window

`Document::save` (`src/editor.rs:188`) compares disk content and then persists a staged replacement. `changes::undo` (`src/changes.rs:270`) reads/computes expected contents and then writes/removes separately. An agent can modify a file between comparison and replacement; canonical path checks also precede later filesystem operations.

**Fix:** design a Windows file-identity/share-mode protocol for cooperating writers, revalidate identity at replacement, and keep recoverable backups. Add adversarial concurrent-write and junction-swap tests. Existing tests prove ordinary stale edits are rejected, not that every interleaving is safe. No race exploit was reproduced; this is a data-loss and path-hardening risk, not a demonstrated sandbox escape.

### R4 — Medium: existing extracted runtime is trusted by filename

`Runtime::install` (`src/runtime.rs:78`) derives a noncryptographic content stamp from bundled bytes and skips writing when a file with that name already exists. It does not compare existing file bytes with the embedded runtime.

**Fix:** verify SHA-256 or exact bytes before use and replace mismatches safely. Prefer signed release artifacts and an attested embedded hash. A same-user process can already modify much of this user's environment, so this behavior is not presented as a privilege escalation. It can also allow accidental cache corruption to persist.

### R5 — Low: file watching can accumulate events and synchronous I/O

`Document::open` (`src/editor.rs:108`) creates an unbounded event channel for each open document and watches the parent directory. Many documents in a busy directory multiply event delivery. Tick processing (`src/main.rs:1648`) reads changed files on the UI update path. The project tree watcher already uses a bounded channel and overflow marker, which is a useful model.

**Fix:** share directory watchers, coalesce/bound events, drain queues promptly, and move file reading off the UI update thread. Measure responsiveness with many files and sustained agent writes.

### R6 — Low: transport and project execution trust could be clearer

`agents::endpoint` (`src/agents.rs:204`) permits HTTP for remote model/MCP endpoints; cloning also permits HTTP despite its HTTPS/SSH error text. HTTP to a nonlocal host can expose source, prompts, credentials, or repository contents in transit. Explicitly running project ESLint loads project-supplied executable JavaScript (`src/diagnostics.rs:149`); no separate project trust gate was observed for that action.

**Fix:** default external endpoints/clones to HTTPS, preserve deliberate loopback development support, and explain insecure exceptions. Identify project tools as code execution before first use in an untrusted workspace. These operations are user initiated; merely opening a project was not shown to execute ESLint automatically.

## Validation results and limits

| Check | Result | Evidence |
| --- | --- | --- |
| Strix repository discovery | Blocked by repeated authentication response; no scan created | Three connector responses in this chat |
| Root tests, normal profile | 18 passed, 2 permission-related failures | `test.log` |
| Root tests, isolated profile | 20 passed | `test-isolated.log` |
| Root formatting | Failed | `format.log` |
| Root strict Clippy, all targets | Failed in build script; later lint status unknown | `clippy.log` |
| Root release build, locked/offline | Passed in 5m 04s; embedded the existing debug Herdr runtime | `release.log`, `artifact-hashes.txt` |
| Root RustSec audit | 0 vulnerability-list entries; 1 unsoundness and 8 maintenance warnings | `dependencies.json` |
| Herdr RustSec audit | 3 vulnerability-list entries; 5 unsoundness and 4 maintenance warnings | `herdr-dependencies.json` |
| Herdr full tests/security suite | Not run; prescribed `just` command is unavailable and pinned Rust 1.96.1 is not installed | Local tool inventory; `herdr/AGENTS.md` |
| GUI, real agent login, ConPTY, signed installer, clean-machine deployment | Not validated | Requires runtime/package acceptance testing |

The root build uses installed Rust/Cargo 1.96.0. The installed toolchain inventory does not include Herdr's pinned 1.96.1. Existing Herdr binaries let root tests avoid proving that the runtime can be rebuilt from source. This report does not attest the contents of that prebuilt executable.

## Recommended order of work

1. **Before release:** patch Herdr JSON dependencies, review all unsoundness warnings, rebuild the embedded runtime from source, remove release placeholder fallback and stale/debug artifact reuse, and require an actual runtime smoke test.
2. **Restore quality gates:** fix both Clippy build errors and formatting, rerun Clippy through application code, introduce Kestrel CI, isolate test profiles, and audit both lockfiles with unsoundness denied.
3. **Reliability work:** helper timeouts/cancellation, bounded snapshots and event queues, recovery backups and concurrency tests, extracted runtime verification.
4. **Complete assessment:** restore Strix authentication and run its desktop/source scan; execute Herdr's prescribed checks with its pinned toolchain; test GPU/device-loss handling, terminal teardown, agent failures, project switching, installer upgrade/uninstall, and signing on clean supported Windows systems.

Release acceptance requires a clean Windows build with no pre-existing Herdr artifacts, passing quality gates, reviewed advisory reachability, and successful project open -> runtime start -> command execution -> shutdown from the distributed package.

## Evidence files

- [Root dependency audit](dependencies.json) and [Herdr dependency audit](herdr-dependencies.json)
- [Passing isolated tests](test-isolated.log) and [original restricted-profile tests](test.log)
- [Release build](release.log) and [artifact SHA-256 hashes](artifact-hashes.txt)
- [Strict Clippy failure](clippy.log), [formatting failure](format.log), and [lru dependency path](dependency-paths.log)

Generated advisory database and isolated test-profile directories are local audit support data, not source changes or release artifacts.
