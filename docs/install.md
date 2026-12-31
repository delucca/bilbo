# Install

This page shows how to get bilbo on a machine, upgrade it and remove it. It covers the installer, the Nix flake and a build from source. After you install, run `bilbo setup` ([Set up bilbo](guides/setup.md)).

## What you need

The installer needs macOS on Apple silicon, or Linux on x86_64 or arm64 with glibc 2.35 or newer. On NixOS, use the flake. bilbo has no build for an Intel Mac.

To keep a PDF, the machine needs the program `pages.pdf.program` names, `pdftotext` by default: bilbo brings none.

Claude Code, Codex and Antigravity are each optional: a tool whose program setup does not find under its default name is `skipped`.

## Install with the installer

This installs the latest release:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/delucca/bilbo/releases/latest/download/bilbo-installer.sh | sh
```

It puts one file, `bilbo`, in `$XDG_BIN_HOME`, or in `~/.local/bin` when that is not set. bilbo carries its plugin, so there is nothing else to install. Then open a new terminal and run `bilbo setup`.

The installer writes the binary and, in `$XDG_CONFIG_HOME/bilbo`, or `~/.config/bilbo` when that is not set, the receipt `bilbo-receipt.json`. When the folder is not on your `PATH`, it also writes `env.sh` and `env.fish` there, adds a line to `.profile`, to each of `.bashrc`, `.bash_profile` and `.bash_login` that is there, and to `.zshrc` or `.zshenv`, and writes `~/.config/fish/conf.d/bilbo.env.fish`. `curl ... | BILBO_NO_MODIFY_PATH=1 sh` stops the `PATH` edits.

## Try it with Nix

The Nix sections need Nix with flakes. The flake builds for `aarch64-darwin`, `aarch64-linux` and `x86_64-linux`.

```sh
nix run github:delucca/bilbo -- --version
```

It prints `bilbo <version>`.

## Install into your profile

```sh
nix profile install github:delucca/bilbo
```

That puts `bilbo` on your `PATH`. Newer Nix calls this verb `add`; 2.34 still takes `install`, with a warning. Then run `bilbo setup`.

## Install with a flake

Add the flake as an input, then put its package among your home-manager packages. Without the second step nothing is on your `PATH`.

```nix
# at the top level of your flake.nix
inputs.bilbo.url = "github:delucca/bilbo";

# in your home-manager configuration, where `home.packages` is home-manager's option
home.packages = [ inputs.bilbo.packages.${pkgs.stdenv.hostPlatform.system}.default ];
```

Then run `bilbo setup`.

## Install with home-manager

The flake has a home-manager module. It puts the package on your profile and runs `bilbo setup` at each activation, with no terminal at standard input, so that setup asks nothing.

The module writes into your config file only the keys of `settings`, and has no option for a removal. The `bilbo setup` it runs can still add the `[[follow]]` table of the notes folder to your config file, as a setup you run yourself does.

A key that cannot be set, or a setup that fails, does not fail the activation: their lines say what is left.

```nix
imports = [ inputs.bilbo.homeManagerModules.default ];

programs.bilbo = {
  enable = true;
  # the notes folder bilbo setup makes and follows
  notes = "/home/me/notes";
  # a folder that holds another plugin than the one bilbo carries, given as --plugin
  plugin = "/home/me/my-plugin";
  # a program that is not on the activation's PATH; codex and agy work the same way
  claude = "/home/me/.local/bin/claude";
  # false keeps bilbo setup off that tool
  tools.codex = false;
  # keys of the config file, written with bilbo config set before setup runs
  settings = {
    "derive.enabled" = true;
    "derive.all" = [ "session" ];
  };
};
```

The option `package` defaults to this flake's package. `settings` takes keys of the config file with their values, each a boolean, a number, a text or a list of them: each activation writes each key with `bilbo config set` before `bilbo setup` runs, so a `setup.` key there shapes the timers setup writes. A key you change by hand is set back at the next activation, and a key you take out of `settings` stays in the file until you remove it. A table, such as `llm.anthropic.api.headers`, and every key you leave out of `settings` go in the config file: set them with `bilbo config set` or an editor. The values land in the Nix store, which every user of the machine can read: put no API key there.

A `bilbo setup` you type into a shell is not the activation's run, and it would install into a tool that `tools.<tool>` keeps out. [With home-manager](reference/commands.md#with-home-manager) lists what the activation sets.

## Build from source

In a checkout of the repository, build the package and ask the result for its version:

```sh
nix build
./result/bin/bilbo --version
```

A `bilbo` built any way carries its plugin. The release's binary can be copied to another machine as it is. The one `nix build` makes needs its Nix store. [CONTRIBUTING.md](../CONTRIBUTING.md) covers the development build.

## Upgrade

Get the new bilbo, then run `bilbo setup` again. From the installer, run the `curl` line again: it gets the latest release. From a profile, `nix profile upgrade bilbo` gets the new package. With home-manager the activation runs setup for you.

From the installer, the timers run the new program at once, since it has the same path. From Nix, they run the old program until you run `bilbo setup`, and stop when Nix collects it. In both, each tool keeps the plugin of the version before until you run `bilbo setup`, and the skills are one version behind.

From 1.1 to 1.2 the search index is made again once, because bilbo reads a new kind. Until then `recall` says that the index was made by another bilbo and `digest` lists nothing. Run `bilbo reindex` right after the upgrade, or the next run of the timer does it. Nothing else is asked of you: your settings and what bilbo keeps stay as they are. If you go back to 1.1, `recall` needs the index made again too, and a follow of `conversation` fails there with `unknown kind`.

An agent session that is open during the upgrade keeps the plugin it started with. Start a new one to get the new plugin. Setup deletes no older copy of the plugin, because an open Claude Code session runs its hooks from the copy it started with. `bilbo setup --remove` deletes them.

A unit runs this bilbo by its own path, so a bilbo at another path needs a new `bilbo setup`, and a step that is as it should be is `kept`.

## Coming from 0.20

This bilbo is another program with the same name. These points are what changes for a machine that has bilbo 0.20.

1. Before you switch, run `bilbo setup --remove` with 0.20. This bilbo's setup changes nothing of another name, bilbo 0.20's launch agents among it, so 0.20's services would keep running. That removal leaves 0.20's program in place, and it has the same name as this one: remove it the way you installed it, so that the `bilbo` on your `PATH` is this one.

2. Your notes need no conversion. The folder your agents write notes in defaults to the notes folder 0.20 used, and setup follows it as Markdown.

3. The store is new and by default sits beside `notes`, in `store`. This bilbo refuses a store root that holds 0.20's `notes/` or `library/`. A `BILBO_HOME` you set for 0.20 sets this bilbo's store root too: unset it or point it at a folder of its own.

4. By default it reads `config.toml` in the config folder and nothing of 0.20's `config`: set your keys again, or let setup ask. A `BILBO_CONFIG` you set for 0.20 still names 0.20's file, and this bilbo would read it: unset it or point it at your `config.toml`.

5. The default state and cache folders are the ones 0.20 used. While 0.20 still runs on the machine, set `paths.state` and `paths.cache` to folders of their own.

6. Some of 0.20 is gone: search by meaning and the embedder, note history and `restore`, scopes, devices, sync and the relay, and the verbs `new`, `check`, `index`, `watch` and `library`.

What stands in their place:

- A note is a Markdown file in the notes folder, or what `bilbo remember -` keeps ([Choose what bilbo keeps](guides/keeping.md)).
- A source is a page that `bilbo remember` keeps ([The library](guides/library.md)).
- An older version of a file stays readable as a generation ([Concepts](concepts.md#entry-record-and-generation)).
- `--in` with tags narrows a search ([Search with recall](guides/recall.md#narrow-the-search)).

## Remove bilbo

```sh
bilbo setup --remove
```

It takes out what setup put in, by name: the plugin `bilbo` and the marketplace `bilbo` from Claude Code and Codex, whatever folder they came from, Codex's trust of the hooks of `bilbo@bilbo`, Antigravity's copy of the plugin, the two timers, and, for each provider, the key kept under the name `setup.key.service` holds and the key's file in the state folder. It asks nothing. Each row says `removed`, `absent`, `skipped` or `failed`.

It leaves the notes folder and its files, the config file, the store, the state and cache folders and the timers' logs. This is an example from bilbo's tests of a removal's rows:

```text
claude	removed	bilbo@bilbo and the marketplace bilbo
codex-hooks	removed	2 trust entries of bilbo@bilbo
codex	removed	bilbo@bilbo and the marketplace bilbo
agy	removed	bilbo
refresh-timer	removed	bilbo-refresh.timer
derive-timer	removed	bilbo-derive.timer
api-key	removed	anthropic, openai
```

[Removing it](reference/commands.md#removing-it) says what each row can say. For the `api-key` row, "On Linux a locked keyring looks empty to it." It also deletes every copy of the plugin that setup wrote for each tool it removed. Then remove bilbo the way you installed it.

For the installer, delete `bilbo` in `~/.local/bin`, or in `$XDG_BIN_HOME`. Delete the files `bilbo-receipt.json`, `env.sh` and `env.fish` in `~/.config/bilbo`, or in `$XDG_CONFIG_HOME/bilbo`. If the installer put the folder on your `PATH`, take its line that names `env.sh` out of your shell files and delete `~/.config/fish/conf.d/bilbo.env.fish`.

From a profile, run `nix profile remove bilbo`.

## See also

- [Getting started](getting-started.md)
- [Set up bilbo](guides/setup.md)
