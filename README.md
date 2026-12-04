# bilbo

Durable memory for coding agents.

![A librarian hands a saved note to a coding robot asking, "Didn't we fix this?"](docs/assets/bilbo-readme.png)

**Your agent has been here before. bilbo kept the notes.**

A new session starts with nothing of the last one. The bug you fixed, the decision you settled and the odd test failure you tracked down are out of its context.

bilbo keeps the sessions of Claude Code, Codex and Antigravity that it follows, and the Markdown notes you point it at, in one store on your machine, and searches them. With its plugin, a hook runs at a session's first prompt and can hand your agent pointers to what bears on it, and skills let your agent search, keep a note and cite a source. You rarely need to type a `bilbo` command yourself. A model can also write notes about sessions that have stopped growing, and that is off by default.

<details>
<summary>Contents</summary>

- [See it work](#see-it-work)
- [Install](#install)
- [Quick start](#quick-start)
- [What you get](#what-you-get)
- [What you do and what your agent does](#what-you-do-and-what-your-agent-does)
- [Common commands](#common-commands)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [License](#license)

</details>

## See it work

The two outputs in this section come from a real run against a small made-up garden of sessions and notes. Yours show your own sessions and notes.

**What the hook can hand your agent.** At a session's first prompt the plugin's hook runs `bilbo digest`, which reads the prompt from a JSON object on standard input. This is what it printed for a first prompt about the greenhouse:

```console
$ echo '{"session_id":"task-0001","prompt":"Order the greenhouse glass before the supplier closes for the winter"}' | bilbo digest
files: 1 may bear on this prompt; bilbo read <ref> outlines it
7H2D4F6GRN	file:/home/me/vault/projects/greenhouse/order.md	Greenhouse order
```

**A search that finds an earlier session.** `bilbo recall` printed this. The `searched` line is on standard error, and the hit is a header with the ref and the number of lines, then those lines:

```console
$ bilbo recall --kind session thin the carrot rows
bilbo: searched 35 entries
=== RRRK5DC889#r1-4	9 lines
Session started 2026-11-07 08:01 UTC:
user: Thin the carrot rows in the north bed, then tell me how many seedlings are left.
assistant: I'll count the rows first.
tool_use Bash:
command: wc -l beds/north.csv
description: Count the rows
tool_result Bash:
42 beds/north.csv
assistant: Thinned the north bed from 42 carrots to 30. Thin again once the second leaves show.
```

[Getting started](docs/getting-started.md) walks through steps like these on your machine, and [Search with recall](docs/guides/recall.md#when-recall-beats-grep) says when `recall` beats `grep`.

## Install

You need Nix with flakes, on `aarch64-darwin`, `aarch64-linux` or `x86_64-linux`. Try bilbo without installing it:

```sh
nix run github:delucca/bilbo/next -- --version
```

It prints `bilbo <version>`. bilbo installs from its Nix flake or from a build of the source; [Install](docs/install.md) covers the flake input, home-manager, a build from source, coming from 0.20 and removal.

## Quick start

Install bilbo first, with the steps in [Install](docs/install.md).

**1. Run setup.** At a terminal, `bilbo setup` asks what is not decided yet, such as which tools to work with, whether to search your own notes and whether a model should write notes about your sessions, then shows what it will do. It "saves and installs nothing until you answer Yes".

```sh
bilbo setup
```

This is an example of the report from bilbo's tests, for a machine where Claude Code is the one tool found and an API key was given. Your lines follow your machine and your answers.

```text
◆  Agents' notes       Created ~/notes
◆  Claude Code         Added bilbo
○  Codex               Not found on this machine
○  Codex permissions   Left out with Codex
○  Antigravity         Not found on this machine
◆  Sessions and notes  Scheduled a check every 10 minutes
◆  API key             Saved in your macOS keychain
◆  AI notes            Runs every 30 minutes

◆  Setup done: 5 set up, 3 left out
   To change an answer later, run bilbo setup --ask
```

**2. Use it through your agent.** Start a new session in Claude Code, Codex or Antigravity. Its first prompt can come with pointers to what bilbo keeps on it. Try `What do we know about <topic>?`, and later `Save this as a decision: <text>`. Your agent runs the commands.

**3. Try the commands yourself.** Keep a note from standard input, then search for it:

```console
$ echo 'The spare felt for the shed roof is on the top shelf.' | bilbo remember - --tag garden
bilbo: kept the note as 01M918CE3WQYS1FZ28QNX4MFNQ
bilbo: tagged 1 entry
bilbo: tag:garden is new
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 1, raw bytes 81, stored bytes 335
```

```console
$ bilbo recall felt shed roof
bilbo: searched 35 entries
=== 5N3K8QW1ZX#r1-6	8 lines
---
id: 01JC5Q3V7XKM4P8R5N3K8QW1ZX
---

# The shed roof

The felt on the shed roof leaks at the ridge. Two sheets are enough to patch it.

=== 28QNX4MFNQ#r1	2 lines	note
2026-12-04
The spare felt for the shed roof is on the top shelf.
```

The garden also holds a file about the shed roof, so the first hit is a chunk of that file. The note is the second hit, and its header ends with `note`.

## What you get

- **Sessions that outlive their files.** A session bilbo has kept stays searchable after its tool deletes the file: [Choose what bilbo keeps](docs/guides/keeping.md).
- **Your Markdown folders.** A folder you check at setup is followed as Markdown, and by default setup makes a notes folder for your agents, `setup.notes`, and follows it as Markdown: [Set up bilbo](docs/guides/setup.md).
- **Search that needs no folder.** "With no `--in` everything is searched": [Search with recall](docs/guides/recall.md).
- **An agent plugin.** Four skills, `note`, `recall`, `reference` and `remember`, and a hook that runs `bilbo digest` at a prompt: [What your agent does with bilbo](docs/guides/agents.md).
- **A library of sources.** A page or a PDF kept as a source, and citations that `bilbo cite` checks: [The library](docs/guides/library.md).
- **Optional notes by a model.** `bilbo derive` writes notes about entries that stopped growing, with a model you configure, and `derive.enabled` is `false` by default: [AI notes](docs/guides/ai-notes.md).

## What you do and what your agent does

You install bilbo and run `bilbo setup`, and you run it again after a new bilbo. The rest happens in the conversation:

| You say | Your agent |
|---|---|
| "What do we know about X?" | Searches with the `recall` skill (`bilbo recall`) and reads a hit further with `bilbo read` |
| "Note this" or "save this as a decision" | Writes or updates a Markdown note in the notes folder with the `note` skill |
| "Remember this page" | Keeps the page as a source in the library with the `remember` skill |
| A question the library answers | Answers with the `reference` skill, citing sources and checking the citations with `bilbo cite` |
| The first prompt of a session | Can get pointers to what bears on it, from the hook's `bilbo digest` |

## Common commands

```sh
bilbo recall <words>         # search what bilbo keeps and print the best chunks and notes
bilbo read <ref>             # print an entry: its outline, or its records a page at a time
bilbo remember <file|folder> # keep a file or a folder as entries
bilbo remember -             # keep a note from standard input
bilbo refresh                # keep what the follows gained or changed
bilbo tag                    # list the tags
bilbo forget <ref>           # take an entry out of recall; what it held stays readable
bilbo config                 # show the settings and where each value came from
bilbo setup --ask            # show the screens that apply, starting from what is set now
bilbo setup --remove         # take the plugin, the timers and the API key out again
```

`bilbo --help` lists the verbs, `bilbo <verb> --help` prints a verb's options, output and exit codes, and [Commands](docs/reference/commands.md) has the rest.

## Documentation

[docs/README.md](docs/README.md) is the index. The wiki is a generated copy of `docs/` on `main`.

- Start: [Getting started](docs/getting-started.md), [Install](docs/install.md), [Troubleshooting](docs/troubleshooting.md)
- Guides: [Set up bilbo](docs/guides/setup.md), [What your agent does with bilbo](docs/guides/agents.md), [Agents with no plugin](docs/guides/no-plugin.md), [Search with recall](docs/guides/recall.md), [Choose what bilbo keeps](docs/guides/keeping.md), [The library](docs/guides/library.md), [AI notes](docs/guides/ai-notes.md)
- Reference: [Commands](docs/reference/commands.md), [Configuration](docs/reference/configuration.md)
- Understand: [Concepts](docs/concepts.md), [Security](docs/security.md)

## Contributing

Pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to build and verify a change, and [AGENTS.md](AGENTS.md) holds the rules for agents working on the repository. Run the tests with `nix develop -c bazel test //...`.

## License

[Apache-2.0](LICENSE)
