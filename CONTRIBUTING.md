# Contributing to bilbo

bilbo is durable memory for coding agents: notes they write and recall, and a library of sources they cite. To use it, start at [docs/README.md](docs/README.md). This page is for changing it, and agents read [AGENTS.md](AGENTS.md), which holds the rules a change must keep. The GitHub wiki is a generated copy of `docs/` on `main`: edit the docs and never the wiki.

## Set up

bilbo is a Rust program built and tested with Bazel, and its Nix flake gives the dev shell that has Bazel. Run the Bazel and Cargo commands below through it, as `nix develop -c <command>`. `nix build`, `nix flake check`, `python3` and `claude plugin validate` run as they are.

## Verify a change

Run the tests with `nix develop -c bazel test //...`, or one layer with `--config=<layer>`. [docs/testing.md](docs/testing.md) names the layers.

Run the lint build with `nix develop -c bazel build //... --config=lint`. It runs clippy and rustfmt.

The dev shell has no `cargo`. `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings` must pass too. Run them through the wrapper, with the arguments after `--`:

```sh
nix develop -c bazel run @rules_rust//tools/upstream_wrapper:cargo -- test --locked --manifest-path "$PWD/Cargo.toml"
nix develop -c bazel run @rules_rust//tools/upstream_wrapper:cargo -- clippy --locked --all-targets --manifest-path "$PWD/Cargo.toml" -- -D warnings
```

Run `nix build` and `nix flake check` on a tree git knows whole: a flake in a checkout sees only what git tracks, so a new file that is not yet added is not built.

On every pull request and every push to `main`, `.github/workflows/ci.yml` runs two jobs on Linux: `verify` runs `cargo fmt --check`, clippy and `cargo test` with the toolchain `rust-toolchain.toml` names, and `nix` runs `nix flake check` for `x86_64-linux`, which builds the package and checks the home-manager module: the package's tests run in Darwin's Nix sandbox alone, since Linux's gives `/` a mode bilbo refuses. A pull request reaches `main` only when both pass.

## Write tests

Read [docs/testing.md](docs/testing.md) first: it says which layer a test belongs to.

## Change what a verb prints

Read [docs/output.md](docs/output.md) first. A change to a line a verb prints changes the reference page and the guides that show that line.

## Edit the docs

`docs/` is the source of the wiki. Write one paragraph a line, and give each page an H1 of letters, digits, spaces, `_` and `-`. Copy an output from a run of the built binary or from a baseline in `apps/cli/tests/snapshots/`, never write it by hand. To link a verb's reference, link its `##` heading in [docs/reference/commands.md](docs/reference/commands.md).

Check the conversion before you push. From the repository's root:

```sh
pages=$(mktemp -d)
python3 .github/wiki.py docs "$pages" https://github.com/delucca/bilbo &&
  ls "$pages"
```

The converter prints nothing and exits 0 when every page converts, and `ls` lists the pages it wrote. A stop is one line that starts `wiki.py: ` and says what is wrong and in which page. It needs Python 3.8 or newer and nothing else. When you change the converter, run `python3 .github/wiki_test.py`: it runs the converter on small made-up pages, for its stops and for look-alikes that must pass, and checks what each gives.

## Change the plugin

After touching `plugins/`, run `claude plugin validate . && claude plugin validate plugins/bilbo`. Each prints one warning, for the version Claude's manifests leave out on purpose. Never pass `--strict`.

## Releases

A version lives in three files: `workspace.package.version` in `Cargo.toml`, `BILBO_VERSION` in `tools/bazel/version.bzl` and `version` in `plugins/bilbo/.codex-plugin/plugin.json`. After you change the version, run `cargo update --workspace`, then repin Bazel as AGENTS.md says. `apps/cli/tests/release.rs` checks the first two against each other.

`.github/workflows/release.yml` comes from dist and is never edited by hand. Regenerate it after a change to `dist-workspace.toml`:

```sh
nix shell --inputs-from . nixpkgs#cargo-dist nixpkgs#cargo -c dist generate
```

Push only `v<version>` tags, from `main`. A tag with a prerelease suffix, such as `v1.1.0-rc.1`, makes a prerelease, which GitHub's latest release skips. A tag with no suffix becomes the latest release and moves everyone who installs from `releases/latest`.

Run `cargo test --locked` through the wrapper before a tag: dist builds without `--locked`, so a stale `Cargo.lock` would pass its build.

To bump dist, change `cargo-dist-version` and the flake's nixpkgs pin together, check each commit that `[dist.github-action-commits]` names with `gh api repos/<owner>/<repo>/git/ref/tags/<tag>`, then generate again.

## License

bilbo is licensed under Apache-2.0, as [LICENSE](LICENSE) says.
