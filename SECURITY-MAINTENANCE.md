# Security maintenance and release acceptance

## Dependency policy

Audit both `Cargo.lock` and `herdr/Cargo.lock` with `cargo audit --deny unsound --deny yanked`.
Security and unsoundness findings block the Windows CI job. Dependency updates
must reach a rebuilt embedded executable; changing only a lockfile is insufficient.

Herdr now resolves serde_json 1.0.157, anyhow 1.0.105, rand 0.8.8, rustix 1.1.6,
and tokio 1.53.3 to address the audit's advisories. Both dependency graphs use
the documented [LRU panic-safety backport](vendor/lru/KESTREL-PATCH.md).
The path dependency is outside cargo-audit's advisory matching; its regression
and upstream tests are an explicit part of release verification.

Yanked runtime versions of serde/serde_core/serde_derive 1.0.229 and
pin-project-lite 0.2.17 were updated to 1.0.230 and 0.2.19 respectively.

## Maintenance notices retained for compatibility

The RustSec maintenance notices remain visible in CI. They are not ignored
security vulnerabilities and do not assert exploitability:

| Dependency family | Follow-up and constraint |
| --- | --- |
| bincode 1 and 2 | Upgrade upstream serialization when compatible. Herdr's frozen protocol encodings must remain supported; replacing the codec merely to silence a maintenance notice would break clients. |
| paste, yaml-rust | Track upstream Iced/highlighter dependency updates; these are transitive dependencies. |
| rustybuzz, ttf-parser | Track upstream renderer/font-stack migration to maintained libraries; qualify font rendering after changes. |
| zbus_names, zvariant, zvariant_derive | Track the parent D-Bus dependency upgrade. These lockfile entries also cover non-Windows platforms. |

Review these notices on every dependency update. Remove the LRU backport once
both upstream graphs accept lru >=0.18.2. Do not blanket-ignore new advisories.

## Data safety and trust

Existing files are compared and updated through an exclusive Windows handle,
and their previous contents are copied to the user's recovery directory first.
This avoids the previous read-then-replace race with other writers. Updates
use the held handle and preserve the file's identity and ACL. Readers cannot
observe partial writes while the exclusive handle is open. A crash or disk
error can still interrupt an in-place write; recovery copies provide the
previous contents. This is not a general filesystem sandbox. In particular,
untrusted same-user processes can mutate parent directories before file
creation, change user configuration, or modify the application itself.

Helper process trees run in Windows jobs, with time and output limits. Limits
return errors to the existing UI; cancellation currently occurs on timeout or
when the owning process exits. Normal long-running interactive terminal
sessions are separate from these bounded helper commands.

## Remaining environment-dependent acceptance

The repository can automate source builds, tests, audits, and a real embedded
runtime/shell smoke test. These do not replace qualification of a distributable:

Release PE checks reject dynamic MSVC runtime imports and non-x64 images and
compare the staged embedded runtime with the release runtime built from source.
Both application and runtime use static MSVC runtime linking.

- Sign the final application/package with the publisher's certificate and
  validate its signature on a clean supported Windows machine.
- Validate installer upgrade/uninstall, redistributables and ConPTY packaging,
  GPU/device-loss behavior, and interactive agent authentication.
- Reconnect Strix and run its source/desktop scan against the final revision.
  The original connector authentication loop prevented a Strix assessment.

No publisher certificate or installed production package was supplied. Do not
describe an unsigned executable or local test result as completed production
distribution acceptance.

On the local audit machine, the EFS encryption fixture returned Windows error
50 (ERROR_NOT_SUPPORTED). The remaining 3,523 runtime Rust tests passed; the
EFS test remains required on a capable host and is retained in the full CI recipe.
