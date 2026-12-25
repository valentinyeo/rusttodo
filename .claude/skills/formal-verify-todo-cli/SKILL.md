---
name: formal-verify-todo-cli
description: Property-based and exhaustive bounded state-machine verification for todo-cli-rs store persistence, panel selection/order invariants, dock config parsing, and dictation lifecycle.
---

# Formal Verification for todo-cli-rs

## Covered Properties

1. **Panel display order and selection safety (`src/core/panel_model.rs`, `src/core/store.rs`):** Across every sequence of up to 40 add, toggle, edit, delete, scroll, move, clear-done, and clear-all actions, `order` is always a permutation of `0..len`, every active task precedes every done task, `selected` is `None` when empty and strictly `< len` otherwise, `scroll <= len.saturating_sub(visible_rows)`, and `TodoStore::parse(&store.serialize()) == store`.
2. **Selective purge soundness (`TodoStore::clear_done`):** Clearing checked items removes only `done == true` tasks and preserves every open task in its exact relative order.
3. **Config boundary safety (`DockConfig::parse`):** Arbitrary UTF-8 strings never panic and always produce a `dock_width` within `150..=3000` that round-trips cleanly.
4. **Secret non-leakage (`ApiKey::fmt`):** `Debug` formatting never contains the raw API key string.
5. **Dictation lifecycle (`DictationState`):** Exhaustive check across all 5 states proves recording cannot start without a key and transitions follow the valid lifecycle graph.

## Tool & Scope

- **Tool:** Rust `proptest` (512 generated action sequences per property) + exhaustive enum state-space exploration on the real Rust domain code (`tests/formal_invariants.rs`).
- **Why:** Verifies the actual compiled Rust functions directly with zero model-to-code drift and runs on GitHub Actions free runners with zero extra toolchain install.
- **Bounds & Exclusions:** Bounded to action sequences of length `1..40` and task text up to 512 bytes. Does not model Win32 OS message queue preemption or hardware audio driver failures.

## How to Run

On GitHub Actions (never on shared VPS hosts):

```sh
cargo test --test formal_invariants
python3 .claude/skills/formal-verify-todo-cli/scripts/check-mutation.py
```

## Mutation Proof

`check-mutation.py` runs `cargo test --test formal_invariants --features break-invariant`, which intentionally mutates `TodoStore::clear_done` to drop open tasks too, proves the formal verifier FAILS with a minimal counterexample, and then verifies the unmutated build PASSES.

## Coverage Record

- Files: `src/core/store.rs`, `src/core/panel_model.rs`, `src/core/config.rs`, `src/core/dictation_core.rs`
- Sync status: audited after rustfmt + Win32 compile fixes (zero behavioral change to verified properties)
