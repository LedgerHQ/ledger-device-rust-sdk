# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Repository Layout

Cargo workspace (resolver 2) with four member crates:

- `ledger_device_sdk/` — High-level safe Rust SDK (IO, crypto, NVM, UI, swap). This is the crate apps depend on.
- `ledger_secure_sdk_sys/` — Low-level FFI bindings to Ledger's C SDK. The `build.rs` here (~1100 lines) is the heart of the build system: it clones or locates the C SDK, compiles a subset of it via `cc::Build` (typically using `clang` by default), uses `arm-none-eabi-gcc` to locate the GCC sysroot and prebuilt libraries, generates bindings via `bindgen`, and emits ELF metadata sections (`ledger.target`, `ledger.api_level`, …). Per-device defines, linker scripts, and SDK config live under `ledger_secure_sdk_sys/devices/{apex_p,flex,nanosplus,nanox,stax}/`.
- `include_gif/` — Proc macro for embedding images (GIF/PNG → NBGL/BAGL) at compile time.
- `testmacro/` — Test harness for `#![no_std]` environments.

## Targets and Conditional Compilation

The SDK targets **5 devices**, built with the built-in `thumbv6m-none-eabi` (Nano X) / `thumbv8m.main-none-eabi` (others) triples. `cargo ledger` (1.18.0+) passes the device settings as `build.rustflags`: `-Crelocation-model=ropi-rwpi`, `link_wrap.sh`, the device link scripts and the `ledger_device` cfg. Custom JSON target specs are gone (sys 1.20.0); the build scripts stop with an explanation when the cfg, the relocation model, the link scripts or the triple are wrong. Always gate device-specific code with `#[cfg(ledger_device = "...")]`, never `target_os` (it is `none` on the built-in triples):

- `nanox`, `nanosplus` — Button devices (NOT `nanosp`). Default UI is the `ui` module (BAGL); opt into NBGL with the `nano_nbgl` feature.
- `stax`, `flex`, `apex_p` — Touchscreen devices. The `nbgl` module is mandatory.

Inside `ledger_device_sdk`, gate on the capability cfgs that its `build.rs` derives from the device (`emit_capability_cfgs`) rather than on device lists: `ledger_nano`, `ledger_touch`, `ledger_nbgl` (touchscreen, or Nano with `nano_nbgl`) and `ledger_ble`. A new device is then classified once in `build.rs`. Only device-specific facts (NVM page size, Nano X Thumb-1 helpers) and the examples, which apps copy, keep `ledger_device`; apps do not get the capability cfgs.

Re-export logic in `ledger_device_sdk/src/lib.rs` shows the exact `#[cfg]` matrix for `ui` vs `nbgl`.

## Build, Test, Lint

The pinned toolchain is `nightly-2026-09-15` (see `rust-toolchain.toml`). Requires `arm-none-eabi-gcc` and `clang` on the host even for pure-Rust changes (the C SDK is compiled by `ledger_secure_sdk_sys/build.rs`).

Use `cargo ledger` for every device build; a plain `cargo build` lacks the device flags and fails in the build scripts.

```bash
# Check the SDK for a device (the SDK is a library: check, not build)
cd ledger_device_sdk && cargo ledger check stax [-- --features io_new]

# Unit + integration tests, run in Speculos (CI runs this per device)
cd ledger_device_sdk && cargo ledger test nanosplus -- --features unit_test --tests

# Build an example, then run it under Speculos
cd ledger_device_sdk && cargo ledger build stax -- --example nbgl_home_and_settings --features io_new
speculos --model stax ../target/stax/release/nbgl_home_and_settings

# Lint and format — CI rejects warnings
cargo ledger clippy <device> -- -- -D warnings   # run per-crate, per-device
cargo fmt --all --check
```

CI (`.github/workflows/ci.yml`) runs `cargo ledger clippy` for every crate × every device, and `cargo ledger test` in `ledger_device_sdk` on every device (with `unit_test`, plus the `mlkem,mldsa` and `app_storage_*` feature sets). A change that compiles for one target can easily break another — match the matrix when in doubt.

The recommended way to build/test reproducibly is the `ghcr.io/ledgerhq/ledger-app-builder/ledger-app-dev-tools:latest` Docker image (it has the toolchain, `cargo-ledger`, Speculos, and Ragger preinstalled).

Set `LEDGER_SDK_PATH` to point `build.rs` at a local C SDK checkout instead of having it git-clone one.

## Critical Patterns

- **`#![no_std]` + `alloc`.** Use `core::` / `alloc::`; no `std::`. Heap requires the `heap` feature (on by default).
- **Panic handler is mandatory.** Every app calls `ledger_device_sdk::set_panic!(ledger_device_sdk::exiting_panic);`.
- **Position-independent code.** Apps are relocated at runtime. Wrap static accesses with `pic_rs` / `pic_rs_mut` (or the `Pic<T>` helper in `lib.rs`).
- **NVM storage.** Persistent data is declared with the `nvm_data!` macro (an `NVMData<T>` static in `.nvm_data`; `NVMData::new` is deprecated) holding `AtomicStorage` / `AlignedStorage` / `SafeStorage` of an `NvmValue` (see `ledger_device_sdk/src/nvm.rs`). The `NVMData` accessors compute `.nvm_data` offsets from `r9` — do not bypass them.
- **Dual IO modules.** `io_legacy` (default, blocking event loop with `Comm`) vs `io_new` (callback-based, opt-in via the `io_new` feature). `pub mod io` in `lib.rs` re-exports whichever is selected; most NBGL examples require `io_new`.
- **Examples are the canonical usage docs.** `ledger_device_sdk/examples/` is where current NBGL widget, APDU, and PKI/TLV patterns live; prefer reading those over inferring from the API.

## Common Gotchas

1. Device name is `nanosplus`, not `nanosp` (the Speculos `--model` flag uses `nanosp`, but `ledger_device` and `cargo ledger` use `nanosplus`).
2. The `sys` feature on `ledger_device_sdk` re-exports `ledger_secure_sdk_sys` under `ledger_device_sdk::sys` — only enable it when you genuinely need raw FFI; prefer the safe wrappers.
3. The `speculos` feature is a backward-compat alias for `unit_test` (kept for the Sui app).
