# bilbo

<p align="center">
  <img src="docs/assets/bilbo-readme.png" width="600" alt="bilbo: durable memory for coding agents. A librarian hands a saved note to a coding robot asking, &quot;Didn't we fix this?&quot;">
</p>

<p align="center"><strong>Your agent has been here before. bilbo kept the notes.</strong></p>

You fix a bug, settle a design decision and track down a strange test failure. Then a new session starts, and most of that is gone from its context.

bilbo keeps the sessions of Claude Code, Codex and Antigravity, the Markdown notes you choose and the pages you save as sources, in one store on your machine, and its plugin lets your agent search them. You talk to your agent as before: you rarely type a `bilbo` command yourself.

- **Your agent finds what you already worked out.** Ask "didn't we fix this before?" and it searches the earlier sessions: what was asked, what was run and how it ended.
- **A new session can start with pointers.** At its first prompt, your agent can get a short list of the files, sessions and notes that bear on it, before you ask for anything.
- **One memory for three tools.** The sessions of Claude Code, Codex and Antigravity go into the same store, so a session in one can find what you did in another.
- **Sessions outlive their files.** A session bilbo has kept stays searchable after its tool deletes the file.
- **Notes are plain Markdown.** What your agent saves when you say "note this" is a file in your notes folder, and bilbo can search the Markdown notes you already keep.
- **Answers that cite their sources.** Keep a web page, a saved file or a PDF as a source. Asked what the docs say, your agent answers from it with quotes, and `bilbo cite` checks that each quote is in the source it names.
- **It runs on your machine.** Searching needs no account, no server and no model. bilbo sends session text to a provider only if you turn AI notes on, and they are off by default.

<p align="center">
  <a href="#use-it-through-your-agent">Use it</a> &nbsp;•&nbsp;
  <a href="#see-it-work">See it work</a> &nbsp;•&nbsp;
  <a href="#install-and-set-up">Install</a> &nbsp;•&nbsp;
  <a href="#what-your-agent-gets">What your agent gets</a> &nbsp;•&nbsp;
  <a href="#what-it-keeps-and-what-it-sends">What it keeps</a> &nbsp;•&nbsp;
  <a href="#how-well-it-finds-things">How well it finds things</a> &nbsp;•&nbsp;
  <a href="#documentation">Docs</a>
</p>

## Use it through your agent

You install bilbo and run `bilbo setup` once. The rest happens in the conversation:

| You say | Your agent |
|---|---|
| "Didn't we fix this before?" or "what do we know about X?" | Searches what bilbo keeps with `bilbo recall`, and can read a hit further with `bilbo read` |
| "Note this" or "save this as a decision" | Writes or updates a Markdown note in your notes folder, where a later session can find it |
| "Remember this page", with a URL | Keeps the page as a source in the library |
| "What do the docs say about X?" | Answers from the library's sources, and checks with `bilbo cite` that each quote is in the source it names |
| Nothing: you start a session | Can get a short list of the files, sessions and notes that bear on your first prompt |

The first four rows are the plugin's four skills, `recall`, `note`, `remember` and `reference`: each row is what a skill tells your agent to do. The last row is the plugin's prompt hook. [What your agent does with bilbo](docs/guides/agents.md) has the detail.

## See it work

A real Claude Code session, recorded as it ran. The project and the earlier session in it are made up: weeks before, that session fixed a test, and bilbo kept it.

<p align="center">
  <img src="docs/assets/see-it-work.gif" width="100%" alt="A Claude Code session is asked about a test that failed only on CI. The agent loads bilbo's recall skill, runs bilbo recall, and answers with the cause and the fix from the earlier session.">
</p>

Asked about the fix, the agent loads the plugin's `recall` skill, runs `bilbo recall` and answers from the session it finds. [What your agent gets](#what-your-agent-gets) shows that search as text.

## Install and set up

You need Nix with flakes, on `aarch64-darwin`, `aarch64-linux` or `x86_64-linux`. There is no installer and no release binary yet.

If the machine has bilbo 0.20, read [Coming from 0.20](docs/install.md#coming-from-020) before you switch: this bilbo is another program with the same name.

**1. Try it** without installing anything. It prints the version:

```sh
nix run github:delucca/bilbo/next -- --version
```

**2. Install it** into your Nix profile:

```sh
nix profile install github:delucca/bilbo/next
```

Newer Nix calls this verb `add`; 2.34 still takes `install`, with a warning. [Install](docs/install.md) has the flake input and the home-manager module, a build from source, upgrading and removing.

**3. Run setup**, at a terminal:

```sh
bilbo setup
```

It asks which tools bilbo should work with, whether to search Markdown notes you already keep, and whether a model should write notes about your sessions, each only while you have not settled it. Then it lists what it will do, and it saves and installs nothing until you answer Yes. After the Yes it adds the plugin to the tools you chose, by default makes a notes folder for your agents, and installs two timers. One checks for new sessions and for changes in your notes folders, every 10 minutes by default. The other runs AI notes, and its runs send nothing while AI notes are off. [Set up bilbo](docs/guides/setup.md) walks through the screens.

**4. Keep what you already have.** The timer's first pass comes 10 minutes after setup by default. To search your earlier sessions before that, run a pass yourself. A first pass over many sessions can take minutes.

```sh
bilbo refresh
```

**5. Start a new session** in Claude Code, Codex or Antigravity, and ask it `What do we know about <topic>?`.

Run `bilbo setup` again after you upgrade bilbo. `bilbo setup --remove` undoes setup and leaves your notes, your config and the store: [Remove bilbo](docs/install.md#remove-bilbo) says what it takes out and what it can miss.

[Getting started](docs/getting-started.md) walks through these steps and a first search on your machine, with what each prints.

## What your agent gets

**A search.** This is the search the agent ran in the recording, typed at a prompt on the same store. The hit is the earlier session: what was asked, what was run and how it ended. The output is in the plain form, which is what your agent gets. At your own terminal bilbo draws the same result for a person, with marks and colour.

```console
$ bilbo recall -- 'test failed only on CI'
bilbo: searched 35 entries
=== KT84X39XF7#r1-6	18 lines
Session started 2026-11-12 14:21 UTC:
user: test_planting_window fails on CI but passes on my machine. Find out why and fix it.
assistant: I'll run the test here first.
tool_use Bash:
command: pytest tests/test_planner.py -k planting_window
description: Run the failing test
tool_result Bash:
1 passed in 0.12s
assistant: It passes here. I'll look at where the planner gets today's date.
tool_use Bash:
command: grep -n today planner/window.py
description: Find where the date comes from
tool_result Bash:
14:    today = date.today()
assistant: Fixed. planting_window called date.today(), which is the machine's local date.
CI runs in UTC, so late in the evening the two dates differ and the last frost lands a day off.
The function now takes the date as an argument, and the test passes a fixed one.
If it fails on CI again, look for another date.today().
```

**Pointers at the first prompt.** At a session's first prompt the plugin's hook runs `bilbo digest`, and Claude Code, Codex or Antigravity can add what it prints to what your agent reads with the prompt. For the first prompt "Order the greenhouse glass before the supplier closes for the winter", over a made-up garden of notes, it printed this:

```text
files: 1 may bear on this prompt; bilbo read <ref> outlines it
7H2D4F6GRN	file:/home/me/vault/projects/greenhouse/order.md	Greenhouse order
```

The row is a ref, the file's label and its title, and the agent can read the file with `bilbo read`. A first prompt gets a list only when something scores high enough. In the recording nothing did, so the hook printed nothing, and the agent searched when it was asked.

## What it keeps and what it sends

- **It keeps a copy, on your machine.** bilbo copies the text of the sessions and the notes it follows into its store, so a session it has kept stays searchable after its tool deletes the file. It is a copy to search, not a backup: a long encoded string in a session, such as an image, is kept as a placeholder.
- **Your agent's provider sees what your agent reads.** What the hook or a search hands your agent becomes part of its context, and goes where the rest of that context goes.
- **Search matches words, not meaning.** `bilbo recall` ranks passages with BM25. It matches a word by its stem, and can read a misspelt word as a near one the store holds. It does not match by meaning, so ask in the words the text would use. [Search with recall](docs/guides/recall.md#when-recall-beats-grep) says when it beats `rg`, and when `rg` is the better tool.
- **AI notes are off by default.** When you turn them on, `bilbo derive` sends text of the sessions that have stopped growing, and of whatever else your settings name, to the provider you choose, and keeps the notes a model writes about them. [AI notes](docs/guides/ai-notes.md) says what is sent.
- **Forgetting is not deleting.** `bilbo forget` takes an entry out of search, and the store still holds what it held. A key or a password that a session shows can be kept as text with the rest. [Security](docs/security.md) says what bilbo keeps, which requests it makes and what it does not protect.

## How well it finds things

bilbo has a retrieval eval of its own, in [evals/retrieval](evals/retrieval/README.md). It asks 143 questions whose answers are in 403 real coding sessions from 22 projects and not in the projects' files. Each search gets 4,000 tokens of context, and an LLM judge counts how many of a question's facts are in it.

| Search | Facts found |
|---|---:|
| bilbo with AI notes, in the question's project (`--in`) | 73.4% |
| bilbo with AI notes, across all 22 projects | 69.6% |
| bilbo, in the question's project (`--in`) | 64.9% |
| bilbo, across all 22 projects | 62.2% |
| A plain BM25 index of the question's project, for comparison | 61.1% |

- **With no AI notes**, searching all 22 projects at once, bilbo is not told apart from plain BM25 searching one project: the difference is 1.1 points, with a 95% interval of -2.3 to 4.9. In the question's project it is ahead by 3.8 points (0.9 to 7.1).
- **AI notes are the larger gain**: 8.5 points over BM25 (3.8 to 13.5) across all projects, and 12.4 (7.6 to 17.4) in the question's project. They are off by default, and they send session text to a provider.
- **These are an agent's queries.** The figures score the search an agent writes, which is the eval's headline. It also scores a developer's own prompt used as the query, and there bilbo is ahead of BM25 only with AI notes in the question's project (10.7 points, 6.0 to 15.4).
- **Read it as the project's own eval.** The judge is an LLM, and the judge alone moves a score by about a point. The rows were judged on 2026-12-01 and 2026-12-02, bilbo's with the binary built at commit `2f1ce86` of this branch. The eval's own tables label bilbo's rows `bilbo 1.0.0`, and there is no such release yet.

[The eval's results](evals/retrieval/README.md#results) have the scoreboard, with eight other memory strategies, and link to which gaps hold and what each row can and cannot show.

## Commands

These are the commands behind the conversation, for when you want one yourself:

```text
bilbo recall <words>     # search what bilbo keeps and print the best chunks and notes
bilbo read <ref>         # print an entry: its outline, or its records a page at a time
bilbo remember -         # keep a note from standard input
bilbo refresh            # keep what the folders bilbo follows gained or changed
bilbo forget <ref>       # take an entry out of recall; what it held stays readable
bilbo config             # show the settings and where each value came from
bilbo setup --ask        # change an answer you gave at setup
```

`bilbo --help` lists the verbs, and `bilbo <verb> --help` prints a verb's options, output and exit codes. [Commands](docs/reference/commands.md) has the rest.

## Documentation

- [Getting started](docs/getting-started.md): set up, keep a note, find it again and see your agent use it
- [What your agent does with bilbo](docs/guides/agents.md): the prompt hook and the four skills
- [Agents with no plugin](docs/guides/no-plugin.md): use the CLI from any agent that can run a command
- [Commands](docs/reference/commands.md) and [Configuration](docs/reference/configuration.md): every verb and every key
- [Troubleshooting](docs/troubleshooting.md): find a message, then its cause and what to do

[docs/README.md](docs/README.md) is the index of the docs. Read the docs on this branch: until this bilbo is released, the wiki shows the pages of bilbo 0.20.

## Contributing

Pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to build and verify a change, and [AGENTS.md](AGENTS.md) holds the rules for agents working on the repository. Run the tests with `nix develop -c bazel test //...`.

## License

[Apache-2.0](LICENSE)
