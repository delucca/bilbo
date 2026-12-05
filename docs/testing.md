# Testing bilbo

Place tests in the lowest folder containing everything exercised: beside one component; top-level `tests/` only across components. Keep `apps/{cli,serve,macos}` thin; composition lives there, component behavior in `libs/`. Rust and Swift libraries never depend on each other; cross-language suites compose them under `tests/`.

Built so far: `.bazelrc`; `bilbo_test` for Swift in `tools/bazel/swift.bzl` and `bilbo_rust_test` for Rust in `tools/bazel/rust.bzl`, both reading the layers from `tools/bazel/layers.bzl`; the macOS launch test in `tests/e2e/macos/`; the CLI's unit tests (`libs/language/rust`, each word list against the one its source publishes, `libs/settings/rust`, `libs/store/rust`, `libs/entries/rust` with its kinds, the session one on its synthetic fixtures, `apps/cli`, whose unit target also checks `docs/reference/configuration.md` against the key registry and the languages), the contract target of the session kind's Claude dialect (`libs/entries/rust/tests/contract/`: its passages against what the eval's `build.py` printed for the same lines, with an ignored test for the whole eval corpus; `expected.jsonl` there is written by `regenerate.py --build <the eval's build.py>`, a manual tool, and never edited by hand), the acceptance target of the `remember`, follows, `read` and `cite` use cases (`libs/entries/rust/tests/acceptance/`), integration tests (`libs/store/rust/tests/`, the again flag's races among them, `libs/settings/rust/tests/` over the config file on a real disk, `apps/cli/tests/remember.rs`, `apps/cli/tests/sessions.rs`, `apps/cli/tests/read.rs` (every fixture remembered and read back a page at a time, and an ignored test that does the same over a scratch store the done check fills), `apps/cli/tests/cite.rs` (integration: the verb in one process on a scratch store, with a quote of each kind copied from a page of `read`), `apps/cli/tests/setup.rs` (integration: the verb in one process with nothing on `PATH`, a person's run with a scripted terminal, and the save's boundary in `mod saving`), `apps/cli/tests/terminal.rs` (integration: `Tty` at a pty the test opens, its mode and its frames), `apps/cli/tests/timer.rs` over the unit files in `docs/reference/timer/`, `apps/cli/tests/plugin.rs` (integration: the plugin's files as they are on disk, the same files carried in the binary, and its hooks' commands run under `/bin/sh`), `apps/cli/tests/carried.rs` (integration: the carried plugin's copy written, kept and deleted on a scratch disk), `apps/cli/tests/release.rs` (integration: the release workflow's pins, dist's version, the toolchain and the version Bazel builds), and `apps/cli/tests/readback.rs` and the real-folder test of `apps/cli/tests/sessions.rs`, ignored by default: the done checks run them against a scratch store), the targets of `libs/search/rust` (unit: the chunker with a fake tokenizer, the analyzer, the position's encoding, and the inline tests of the tantivy, Qwen and whichlang modules, the detector's answers on each language's measured queries among them; acceptance: the `reindex` use case with fake `Entries`, `Reader`, `Tokens` and `Index`, and the digest's two use cases with a fake `Sessions`; contract: its chunks and terms against what the retrieval eval's bm25 store holds and bm25s gives, and the Qwen token counts against the same store's, with ignored tests for the whole store; integration: the tantivy index on a real disk), `apps/cli/tests/reindex.rs` (integration: `remember` then `reindex` in one process with the real kinds, tokenizer and index, and an ignored test that prints what the index of a done-check store holds), `apps/cli/tests/digest.rs` (integration: the hook's input in and the rows out, in one process with a real store and index), snapshot tests (`apps/cli/tests/`), the output guard `apps/cli/tests/look.rs` (snapshot layer: every `.human.ansi` baseline of `apps/cli/tests/snapshots/` against the rules of [Output](output.md), with the outside values the baselines show listed once in `apps/cli/tests/outside/`), the layout tests (`apps/cli/tests/layout.rs` over `apps/cli/src` and `apps/cli/tests`, and `tests/layout.rs` of `libs/entries/rust`, of `libs/search/rust`, of `libs/derive/rust`, of `libs/llm/rust` and of `libs/setup/rust`, each over its own package with the rules of `tools/rust/layout`; layer integration), the targets of `libs/setup/rust` (unit, the trust's use case with a double of `Hooks` among it; acceptance: the plugin's use case with a double of `Agent`, the timers' use case with a double of `Scheduler` that owns its files, the steps' use case with doubles of `Agent`, `Hooks` and `Scheduler`, and the keep's and the removal's use cases with a double of `Holder`; integration: `program.rs` and `talk.rs` against scripts, and the adapters against the stand-ins of `tools/rust/programs` and a scratch disk, the two schedulers' and the two stores' among them, and `run_for_key` against scripts), the integration target of `tools/rust/programs` (the three tools' stand-ins run as a test runs them, their state and their log read back, the two schedulers' faults, helpers and domains, and the two stores' stand-ins answering as `security` and `secret-tool` were measured), the targets of `libs/pages/rust` (unit: origins, held files' names and records, the redirect's references against the examples of RFC 3986 section 5.4, the media type, the text rules, the suggestion and the page conversion's bounds, on the page fixtures of `fixtures/pages/`; acceptance: the capture's use case with doubles of the fetch, the converter and the extractor; integration: the `ureq` adapter against `tools/rust/provider` on a loopback port, the HTML converter, and the program runner and the `pdftotext` adapter against the one stand-in script `fixtures/programs/stand-in.sh`; layout: its own rules), the integration target of `tools/rust/provider` (its replies over a real socket), `apps/cli/tests/page.rs` (integration: `remember` of a page, a look and a capture's lines in one process with the real kinds, tokenizer and index, the pages answered by the provider on a port of this machine and a PDF read by a double of the port in the test's own process), `tests/e2e/cli/pages.rs` (the built binary on a page, a look and a PDF, with the same provider and the PDF program's stand-in script), the unit target of `tools/rust/screen` (its replay of a terminal's bytes into the rows of a window), the unit target of `tools/rust/layout` (its rules on a toy tree) and its integration target (its walk on a folder that is not there) and e2e tests (`tests/e2e/cli/`). Add other layers as they get something to test.

## Choose a layer

Each layer covers both languages; its name is its Bazel tag. Below, R = `libs/<library>/rust/`, S = `libs/<library>/swift/`.

| Layer | Rust boundary | Swift boundary | Folder |
|---|---|---|---|
| unit | Isolated logic, fakes; no disk/database | Isolated logic, fakes; no disk/AppKit/app | R `src/**`, inline `#[cfg(test)]`; S `Tests/Unit/` |
| contract | Protocol encoding, decoding, validation | Same examples; agreement with Rust | `tests/contract/`; golden requests/responses: `libs/proto/examples/` |
| acceptance | Feature behavior through public API | Feature behavior through API/state models | R `tests/`; S `Tests/Acceptance/` |
| integration | Component with real files/SQLite | Component with real infrastructure/AppKit | R `tests/`; S `Tests/Integration/` |
| snapshot | Rendered text/CLI formatting | Recorded state/rendered views | R `tests/`, baselines alongside; S `Tests/Snapshots/` |
| e2e | Real CLI/serve outer interfaces | Real `.app`, including serve connection | `tests/e2e/{cli,serve,macos}/` |
| release | Shipped CLI executable/runtime dependencies; serve as distributed | Signed, notarized bundle: contents, embedded executables, signing/notarization | `tests/release/` |

Acceptance provides primary feature coverage with fakes: no real disk, AppKit or running products. Integration uses real dependencies without driving complete products. Choose by boundary: baseline comparisons of CLI invocations remain e2e; formatting-library snapshots stay beside the library. Release checks packaging independently; test serve inside the bundle if shipped there, without inventing standalone distribution.

## Declare and write tests

- Each layer folder gets a Bazel target. Rust non-unit component layers share `tests/` with separate targets/source sets.
- Declare through `bilbo_test(layer = "acceptance")` from `tools/bazel/swift.bzl` for Swift and `bilbo_rust_test(layer = ...)` from `tools/bazel/rust.bzl` for Rust; each owns tags and size, the Swift one also `copts`. `desktop = True` marks a screen test and exists only on the Swift macro; Rust has no screen tests yet. A Rust unit target passes its library target through `crate` (`":rust"` under `libs/`); snapshot and e2e targets pass `srcs`.
- Name acceptance tests by feature, with parameterized example tables; no spec IDs.
- Swift uses Swift Testing and `@testable import`; reusable port fakes: S `Testing/`, test-only visibility.
- Assert exact layout numerically in integration; inspect Metal terminal buffer state instead of pixels.
- Compare snapshots with approved baselines. Prefer text, including substantial Rust output deserving review; few pixel snapshots, covering light/dark. Rust snapshots are plain files under the crate's `tests/snapshots/`, listed in the target's `compile_data` and compared with `include_str!`; no snapshot library.
- Screen tests additionally carry `desktop`, `local`, `exclusive`. `desktop` is not a layer. Keep them short: they share user focus/keyboard. `exclusive` serializes them within one Bazel run only; do not run desktop tests from two worktrees at once.

## Exercise real products

Keep e2e to a few smoke flows:

- **CLI:** real `bilbo`, isolated temporary directory; assert stdout, exit code, files, relevant stderr. A screen bilbo shows a person is answered at a pty the test opens, with each key typed as its bytes, and compared through `tools/rust/screen`'s replay of what the terminal got (tests/e2e/cli/tty.rs).
- **Serve:** real binary, isolated state; stdio JSON-RPC responses and process behavior.
- **macOS:** real `.app` through Accessibility; Swift Testing `swift_test` targets. Only these use pinned, signed AXorcist `axorc`, through one wrapper in `tests/e2e/macos/`. Harness owns launch/waits/assertions; driver needs Accessibility permission.

CLI/serve e2e need no desktop.

The CLI e2e target, `//libs/store/rust:unit` and `//libs/search/rust:unit` are `size = "medium"` whatever their layer says, all sized for a full parallel run (the store's unit tests take 8 s alone and up to 40 s beside the rest; search's, which load the tokenizer, 4 s alone, up to 30 s beside the rest and 51 s with two other builds running). The e2e target runs the real binary, which loads the tokenizer in every indexing run and cannot share one, so it takes about 33 s alone and about 67 s beside the rest of the suite, past the 60 s of `small`. `apps/cli/tests/reindex.rs` loads one tokenizer for the whole binary and asks for two workers, for the same reason.

## Run tests

Run `nix develop -c bazel test //...`, optionally adding `--config=<name>`; scope components by replacing `//...`, e.g. `//libs/search/...`. Each configuration replaces the default filter, including desktop tests within a selected layer. `--config=desktop` selects screen tests; `--config=all` selects everything.

```text
test --test_tag_filters=-desktop,-release
test:unit --test_tag_filters=unit
test:contract --test_tag_filters=contract
test:acceptance --test_tag_filters=acceptance
test:integration --test_tag_filters=integration
test:snapshot --test_tag_filters=snapshot
test:e2e --test_tag_filters=e2e
test:release --test_tag_filters=release
test:desktop --test_tag_filters=desktop
test:all --test_tag_filters=
```

## Why

- Local placement keeps component ownership clear.
- Tags select layers across languages; screen access stays opt-in, headless e2e included by default.
- Snapshots only warn of change: review differences; establish correctness through behavioral/numeric assertions.

