
## F3 Manual QA — REJECT (2026-07-15)

`cargo test --workspace --all-features -v` passed, but the listed tests do not establish all plan acceptance criteria.

- `cross_provider_model_selection` manually assigns `app.provider` and `app.model`; it does not drive the `Ctrl+M`/Enter handler (`run_event_loop`), verify `backend_index`/active backend, or verify persistence.
- `settings_apply_persists_config` calls `Config::save` directly; it never invokes Settings Apply, so it cannot validate the event-loop persistence path. `settings_cancel_discards_changes` likewise merely does not mutate or save anything; it does not exercise Settings/Esc.
- CLI partial/all-listing tests reimplement filtering over precomputed `Result`s rather than exercising the central `run_chat` aggregation. Partial failure does not assert failed-provider configuration remains persisted. No test distinguishes zero configured providers from all listings failing. Invalid selection tests only assert an index fallback, not that the fallback is persisted.
- Storage missing-field tests deserialize an empty TOML only: no populated legacy config preservation, malformed selection field fallback, or credential-sentinel serialization test.
- No test covers no available provider opening Settings, nor startup displaying an exact valid saved provider/model choice.

## F2 Code Quality — REJECT (2026-07-15)

- : Enter applies Provider or Model selection but never calls . The modal remains open after a documented confirmation, requiring an extra Escape; Settings is the only selector path that closes itself. Close the selector after a successful selection.
- , , : Ctrl+P opens Settings rather than a Provider selector, and no production caller opens . The Provider branch/title are dead code; either wire Ctrl+P to create that selector or remove the unused variant/branch.

Reviewed unwrap/expect results: all  and  findings in the reviewed TUI/storage paths are test-only; serialization s are bounded by internally defined serializable config types.  preserves input backend/model order, and Ctrl+M correctly resolves the selected flat option back through  and . The production  result is intentionally ignored per inherited context; no additional silent failure found.

## F2 Correction — Complete findings (2026-07-15)

- `crates/jxhn-tui/src/lib.rs:158-194`: Enter applies Provider or Model selection but never calls `app.close_selector()`. The modal remains open after confirmation, requiring an extra Escape; Settings is the only selector path that closes itself. Close the selector after a successful selection.
- `crates/jxhn-tui/src/lib.rs:269-297`, `crates/jxhn-tui/src/model.rs:85`, `crates/jxhn-tui/src/lib.rs:159-166,352`: Ctrl+P opens Settings rather than a Provider selector, and no production caller opens `SelectorKind::Provider`. The Provider branch/title are dead code; either wire Ctrl+P to create that selector or remove the unused variant/branch.

Reviewed unwrap/expect results: all `unwrap()` and `unreachable!()` findings in the reviewed TUI/storage paths are test-only; serialization `expect`s are bounded by internally defined serializable config types. `flatten_model_options` preserves input backend/model order, and Ctrl+M correctly resolves the selected flat option back through `backend_index` and `model_indices`. The production `cfg.save` result is intentionally ignored per inherited context; no additional silent failure found.

Note: the preceding F2 block at lines 12-17 was malformed by shell interpolation; treat the F2 Correction block below it as the canonical record.
