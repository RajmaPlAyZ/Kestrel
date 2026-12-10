# Platform audit remediation

Follow-up to [the original audit](PLATFORM-AUDIT-2026-12-10.md). Changes apply to the local working tree, including the pre-existing build-script/application edits. No commits, pushes, deployments, or changes to the running application session were made.

## Changes

| Audit area | Implemented change |
| --- | --- |
| JSON security advisories | Herdr lockfile updated to serde_json 1.0.157. |
| Dependency safety warnings | Updated compatible anyhow, rand, rustix and Tokio dependencies. Both graphs use a documented local backport of the LRU panic-safety fix; the upstream API remains compatible with the renderer. |
| Yanked dependencies | Runtime Serde packages updated from 1.0.229 to 1.0.230, and pin-project-lite from 0.2.17 to 0.2.19. Verification now also denies yanked versions. |
| Release placeholder | Removed the placeholder path entirely. A failed runtime build now fails Kestrel's build. Tests cannot silently pass by returning early for a placeholder. |
| Debug/stale runtime embedding | Every build invokes Cargo against the vendored source, with a locked dependency graph, explicit Windows x64 target and matching profile. Prebuilt executable discovery and binary overrides no longer bypass source compilation. |
| Toolchain reproducibility | Rust 1.96.1 pinned; explicit Zig setup validates the archive checksum and re-extracts cached contents. Build scripts do not download toolchains. Runtime compilation removes inherited Clippy wrappers and pins its CRT compiler setting. |
| Additional CRT packaging issue | Prior release imported VCRUNTIME140.dll and Windows CRT API-set DLLs. Added static MSVC runtime configuration and a release PE checker for architecture, CRT imports, and embedded-runtime identity. |
| Formatting and Clippy | Applied formatting and fixed the build-script and subsequently exposed application/test lint errors, including redundant conversions, nested conditions, iterator usage, and default-field initialization. |
| Helper processes | New supervisor starts helpers suspended, assigns them to a Windows job before resuming, bounds output, enforces deadlines, and closes descendant-held pipes. ESLint stdin is written concurrently with output capture. Runtime readiness has an overall deadline. |
| Snapshot memory | 64 MiB retained-content budget per snapshot, 20,000-file limit, bounded reads, directory depth limit, cached canonical root, and a visible partial-coverage message. Files without retained bytes cannot be blindly undone. |
| Save/undo races | Existing files are compared and changed through an exclusively held Windows handle. Parent-directory handles prevent rename during the operation, final handle locations and reparse attributes are checked, and absent files are created without replacing concurrent creations. |
| Recovery | Before changing existing content, save a durable recovery copy and path metadata. Retain up to 100 previous-file copies. In-place updates preserve identity and ACL; recovery metadata includes UTF-16 units for Windows paths. |
| Runtime cache integrity | SHA-256 content names and bounded byte comparison before trusting an existing cached executable. Corrupt copies are replaced; unreadable/locked corrupt copies fail safely. |
| Cold-start runtime initialization | The real smoke test exposed tab creation before any workspace existed. Shell and managed-agent launches now establish/select a workspace explicitly; the smoke covers initial workspace creation and a second shell tab. |
| File watching and responsiveness | Coalesced atomic change flags replace unbounded event queues. Disk refreshes run off the UI update thread. Read generations prevent an older background read from superseding a newer confirmed reload or a reopened document. |
| Transport and project trust | Remote model/MCP endpoints require HTTPS; loopback HTTP remains supported. Clones allow HTTPS/SSH. Project ESLint requires an explicit code-execution confirmation. Relative PATH entries are excluded from PowerShell and Git discovery, and background Git helpers resolve an absolute executable. |
| Test isolation | Application checks redirect profile writes into a test profile while retaining the real Cargo/Rustup homes. |
| Missing vendor file | Restored Ghostty's CMake package template from recorded upstream commit 44f2a44df7e8c4a0c6df3f7d872ef3d7ead88e51; added precise exceptions to the broad dist/ ignore rule. |
| Timing-sensitive integration test | Assert meaningful working/idle transitions while permitting legitimate duplicate selection-retry reports; the regression explicitly crosses a poll interval. |
| CI and release validation | Added Windows workflow, a common check script, pinned verification tools, a PE checker, and an embedded-runtime smoke mode that executes a shell command in a temporary project/profile. |

The LRU backport is documented in [its patch record](../vendor/lru/KESTREL-PATCH.md). Cargo audit does not cover path dependencies, so the LRU regression and upstream tests remain mandatory. No blanket security-advisory suppression was added.

The checkout action uses a verified commit pin for [v7.0.1](https://github.com/actions/checkout/releases/tag/v7.0.1), with credential persistence disabled.

## Verification

**Final verification passed:** `scripts/check.ps1 -Release` completed with exit code 0. The release build passed architecture/static-CRT checks and the staged runtime's SHA-256 matched the source-built release runtime. The embedded-runtime smoke returned `Ok(())` after creating a fresh workspace, opening a second shell tab, executing the marker command, and cleaning up the supervised process tree.

Confirmed checks:

- Both dependency graphs passed cargo audit with unsoundness and yanked versions denied after the dependency changes.
- Application: 24 tests passed with the final cold-start/read-generation changes and static-link settings; strict Clippy and formatting passed.
- LRU: 53 unit tests and 43 documentation tests passed.
- Runtime Rust tests: 3,523 passed; 14 skipped/excluded, including the one unsupported EFS fixture described below.
- Runtime maintenance: 150 Python tests passed with 5 platform skips; publishing-workflow tests: 4 passed, 1 skipped.
- Architecture contracts: 6 passed.
- Integration assets: 18 + 9 + 28 tests passed. The corrected timing regression also passed separately.
- Documentation contracts: 7 passed.
- Zig setup script successfully verified and extracted the pinned archive.
- Release build: passed in 6m 37s on the final dependency set; real runtime/shell smoke: passed.

Final application SHA-256: `b2cd62af035261634f9fe6bc829df680b49b71656a3817862a0c07a5a2caca84`.

Final source-built and embedded Herdr SHA-256: `653211e8f93de9ba3b7e12e8890dc3723ee3ac7dc90b997ccadfc510ce19b84a`.

Evidence: [final application/release checks](final-remediation-checks.log), [final smoke result](final-runtime-smoke.log), [final supported runtime tests](herdr-final-tests.log), [maintenance checks](herdr-maintenance.log), [integration/docs contracts](herdr-contracts-final.log), [timing regression](herdr-tui-regression-final.log), and [Zig setup](zig-setup-test.log). Earlier intermediate logs preserve the failures that led to these fixes and are not the final result.

## Coverage limits and remaining work

**EFS environment:** the unfiltered runtime test recipe stopped at `platform::windows::config_backup::tests::encrypted_config_is_rejected_without_plaintext_backup`, because EncryptFileW could not create the fixture (Windows error 50, ERROR_NOT_SUPPORTED). The test was not changed or marked passing. All other selected Rust tests were then run with only that named case excluded. CI retains the full recipe, including EFS; encrypted-file handling needs qualification on an EFS-capable system.

**Maintenance notices:** bincode, paste, rustybuzz, ttf-parser, yaml-rust, and the zbus/zvariant family still have maintenance notices. These remain visible. Replacing serialization or rendering APIs merely to remove a notice can break protocol or rendering compatibility. Their migration constraints and follow-up policy are in [SECURITY-MAINTENANCE.md](../SECURITY-MAINTENANCE.md).

**Strix:** repository discovery was retried and returned the same authentication-loop response. No Strix scan ID or penetration-test result exists. Reconnection is required to run that external assessment against the final committed source.

**Distribution acceptance:** publisher signing, installer upgrade/uninstall, clean-machine qualification, GPU/device-loss scenarios, and real agent authentication require the actual distribution package/environment. No publisher certificate or installed production package was supplied. The source/build fixes and local checks do not establish those outcomes.

**Data-safety scope:** recovery protects previous contents if an in-place write is interrupted; it is not a claim of general filesystem sandboxing or guaranteed survival of every power/storage failure. Interactive terminals remain long-running by design; the new time/output limits apply to helper commands. User-initiated operations currently cancel on timeout or process exit rather than through a new UI cancel button.
