# Panic-safety backport

Base: crates.io lru 0.16.4, MIT (see LICENSE).

RUSTSEC-2026-0253 / upstream https://github.com/jeromefroe/lru-rs/pull/238:
detach the removed node before invoking the key destructor in `LruCache::pop`.
Keep the node boxed until unlinking has completed. Both Kestrel and Herdr use
this path patch because their rendering dependencies require lru 0.16.

Regression: `pop_panic_keeps_remaining_entries_valid` in src/lib.rs.
Remove this vendored backport once both dependency graphs accept upstream
lru >=0.18.2. Cargo audit does not audit path dependencies: keep the regression
test and this explicit provenance record in release checks.
