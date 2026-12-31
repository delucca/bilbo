# bilbo

<p align="center">
  <img src="docs/assets/bilbo-readme.png" width="100%" alt="A coding robot scratches its head and asks, &quot;Didn't we fix this?&quot;, while a small librarian under a huge pack of notebooks hands it a note.">
</p>

<p align="center"><strong>Your agent has been here before. bilbo kept the notes.</strong></p>

You fix a bug, settle a design decision and track down a strange test failure. Then a new session starts, and most of that is gone from its context.

bilbo keeps the sessions of Claude Code, Codex and Antigravity, the Markdown notes you choose and the pages you save as sources, in one store on your machine, and its plugin lets your agent search them. You talk to your agent as before: you rarely type a `bilbo` command yourself.

- **Your agent finds what you already worked out.** Ask "didn't we fix this before?" and it searches the earlier sessions: what was asked, what was run and how it ended.
- **A new session can start with pointers.** At its first prompt, your agent can get a short list of the files, sessions, notes and conversations that bear on it, before you ask for anything.
- **One memory for three tools.** The sessions of Claude Code, Codex and Antigravity go into the same store, so a session in one can find what you did in another.
- **Sessions outlive their files.** A session bilbo has kept stays searchable after its tool deletes the file.
- **Notes are plain Markdown.** What your agent saves when you say "note this" is a file in your notes folder, and bilbo can search the Markdown notes you already keep.
- **Answers that cite their sources.** Keep a web page, a saved file or a PDF as a source. Asked what the docs say, your agent answers from it with quotes, and `bilbo cite` checks that each quote is in the source it names.
- **Chats and email threads too.** bilbo can search conversations that another program exports in [its format](docs/reference/conversation-files.md), and tells your agent that other people wrote them.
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
| Nothing: you start a session | Can get a short list of the files, sessions, notes and conversations that bear on your first prompt |

The first four rows are the plugin's four skills, `recall`, `note`, `remember` and `reference`: each row is what a skill tells your agent to do. The last row is the plugin's prompt hook. [What your agent does with bilbo](docs/guides/agents.md) has the detail.

## See it work

A real Claude Code session, recorded as it ran. The project and the earlier session in it are made up: weeks before, that session fixed a test, and bilbo kept it.

<p align="center">
  <img src="docs/assets/see-it-work.gif" width="100%" alt="A Claude Code session is asked about a test that failed only on CI. The agent loads bilbo's recall skill, runs bilbo recall, and answers with the cause and the fix from the earlier session.">
</p>

Asked about the fix, the agent loads the plugin's `recall` skill, runs `bilbo recall` and answers from the session it finds. [What your agent gets](#what-your-agent-gets) says what that search hands back.

## Install and set up

If the machine has bilbo 0.20, read [Coming from 0.20](docs/install.md#coming-from-020) before you switch: this bilbo is another program with the same name.

**1. Install it.** On macOS on Apple silicon, or on Linux on x86_64 or arm64 with glibc 2.35 or newer (with Nix or on NixOS, [use the flake](docs/install.md#try-it-with-nix)), this installs the latest release:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/delucca/bilbo/releases/latest/download/bilbo-installer.sh | sh
```

It puts one file, `bilbo`, in `~/.local/bin`, or in `$XDG_BIN_HOME` when that is set. bilbo carries its plugin, so there is nothing else to install. [Install](docs/install.md) has what the installer writes, Nix and home-manager, a build from source, upgrading and removing.

**2. Run setup**, in a new terminal:

```sh
bilbo setup
```

It asks which tools bilbo should work with, whether to search Markdown notes you already keep, and whether a model should write notes about your sessions, each only while you have not settled it. Then it lists what it will do, and it saves and installs nothing until you answer Yes. After the Yes it adds the plugin to the tools you chose, by default makes a notes folder for your agents, and installs two timers. One checks for new sessions and for changes in your notes folders, every 10 minutes by default. The other runs AI notes, and its runs send nothing while AI notes are off. [Set up bilbo](docs/guides/setup.md) walks through the screens.

**3. Keep what you already have.** The timer's first pass comes 10 minutes after setup by default. To search your earlier sessions before that, run a pass yourself. A first pass over many sessions can take minutes.

```sh
bilbo refresh
```

**4. Start a new session** in Claude Code, Codex or Antigravity, and ask it `What do we know about <topic>?`.

Run `bilbo setup` again after you upgrade bilbo. `bilbo setup --remove` undoes setup and leaves your notes, your config and the store: [Remove bilbo](docs/install.md#remove-bilbo) says what it takes out and what it can miss.

[Getting started](docs/getting-started.md) walks through these steps and a first search on your machine, with what each prints.

## What your agent gets

Plain text it can read and act on, at two moments:

- **When it searches.** `bilbo recall` hands back the passages that match best, each with a ref. For a session, a passage is the exchange itself: what was asked, what the agent ran and how it ended. An answer is bounded, to 7,500 tokens by default, and your agent reads further from a ref with `bilbo read`. [Search with recall](docs/guides/recall.md#read-a-hit) shows a search and how to read a hit.
- **At a session's first prompt.** The plugin's hook runs `bilbo digest`, and Claude Code, Codex or Antigravity can add what it prints to what your agent reads with the prompt: a short list of the files, sessions, notes and conversations that bear on it, a line each with its ref. A list comes only when something scores high enough, so a prompt that nothing bears on adds nothing. [The first prompt of a session](docs/guides/agents.md#the-first-prompt-of-a-session) shows the lists.

## What it keeps and what it sends

- **It keeps a copy, on your machine.** bilbo copies the text of the sessions and the notes it follows into its store, so a session it has kept stays searchable after its tool deletes the file. It is a copy to search, not a backup: a long encoded string in a session, such as an image, is kept as a placeholder.
- **Your agent's provider sees what your agent reads.** What the hook or a search hands your agent becomes part of its context, and goes where the rest of that context goes.
- **Search matches words, not meaning.** `bilbo recall` ranks passages with BM25. It matches a word by its stem, and can read a misspelt word as a near one the store holds. It does not match by meaning, so ask in the words the text would use. [Search with recall](docs/guides/recall.md#when-recall-beats-grep) says when it beats `rg`, and when `rg` is the better tool.
- **AI notes are off by default.** When you turn them on, `bilbo derive` sends text of the sessions that have stopped growing, and of whatever else your settings name, to the provider you choose, and keeps the notes a model writes about them. [AI notes](docs/guides/ai-notes.md) says what is sent.
- **Forgetting is not deleting.** `bilbo forget` takes an entry out of search, and the store still holds what it held. A key or a password that a session shows can be kept as text with the rest. [Security](docs/security.md) says what bilbo keeps, which requests it makes and what it does not protect.

## How well it finds things

bilbo is measured against nine other memory strategies, in a [retrieval eval](evals/retrieval/README.md) you can run yourself. It asks 143 questions whose answers are in 403 real coding sessions from 22 projects and not in the projects' files. Every strategy searches the question's project and gets the same 4,000 tokens of context, more than most of the tools return by default, and an LLM judge counts how many of a question's facts are in it.

| Strategy | Facts found |
|---|---:|
| **bilbo with AI notes** | **73.4%** |
| **bilbo** | **64.9%** |
| Hindsight | 61.5% |
| Plain BM25 index | 61.1% |
| Embedding search | 46.9% |
| ai-memory | 42.8% |
| mem0 | 39.2% |
| MemPalace | 38.1% |
| Graphiti | 38.1% |
| claude-mem | 30.9% |
| Claude Code's memory files | 11.9% |

- **With AI notes, bilbo finds the most of the ten.** It is about 12 points above the next two, Hindsight and plain BM25.
- **With no model at all, it keeps up with the best of the others.** bilbo's own search needs no LLM and no embedder. It is 3.8 points above plain BM25 (95% interval 0.9 to 7.1) and 18 points or more above seven of the others, four of which need an LLM to build their store.
- **Read it as the project's own eval.** The judge is an LLM, and every row but bilbo's and plain BM25's was judged in an earlier judge setup: the judge alone moves a score by about a point. Searching all 22 projects at once, bilbo finds 69.6% with AI notes and 62.2% without, and the eval cannot tell the second from plain BM25. AI notes are off by default, and they send session text to a provider.

[The eval](evals/retrieval/README.md) says how a score is made and how to run it. Its reference has [the scores by kind of question](evals/retrieval/reference.md#scoreboard), [which gaps hold](evals/retrieval/reference.md#paired-differences) and [what each row can and cannot show](evals/retrieval/reference.md#caveats).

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

[docs/README.md](docs/README.md) is the index of the docs.

## Contributing

Pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to build and verify a change, and [AGENTS.md](AGENTS.md) holds the rules for agents working on the repository. Run the tests with `nix develop -c bazel test //...`.

## License

[Apache-2.0](LICENSE)
