# AI notes

`bilbo derive` can have a model write notes about your finished sessions, so that a later session finds a short account instead of a long transcript. It is off until you turn it on, and turning it on sends text to a provider. This page says what is sent and how to turn it on, bound it and turn it off.

## What a model writes

A model writes notes: paragraphs that each point at a range of records of the entry they were written from, kept as entries of their own. Unless `derive.summary.enabled` is false, it also writes a summary of an entry it may send: one short paragraph about the whole entry. An entry with fewer than `derive.summary.least` tokens of notes or text gets no first summary. [Summaries](../reference/commands.md#summaries) says when one is written.

`bilbo recall` prints notes after the chunks. A row of `bilbo digest` can carry a `note:` field and a `summary:` field. `bilbo read <entry>` prints the summary in the entry's header when the entry has one.

A note in an answer of `recall` looks like this, three lines of one hit: its header, the line that says what it was written from, and its text.

```text
=== AS2KVMSCAF#r3	2 lines	note
01JC5Q3V7XKM4P8R2T6W9YB0DE#g1:r3-19 2026-11-07
The user asked to thin the carrot rows.
```

A note and a summary are a model's words about the records as they were when it wrote them. In a hit of `recall` the header's ref is the note itself, and its first line says which records it was written from.

## What is sent

The reference says: "No bilbo verb but `derive` sends anything, and `derive` sends nothing while `derive.enabled` is false, `llm.provider` is empty, or `derive.all` and `derive.in` are both empty". The sentence is about text sent to a provider.

A call can hold the text of an entry's records, cut into windows, the instruction, and up to `derive.earlier` tokens of the entry's newest earlier notes.

A Yes at `bilbo setup`, once you apply it and it turns sending on, lets bilbo send text from the finished sessions it keeps to the provider you choose. Sessions of a tool you uncheck later and sessions kept by hand are among them. The reference says: "A default follow that a later bilbo adds, as AGY's sessions folder, lets a pass keep sessions it did not keep before: their finished top-level entries can then be sent under the settings in force at that run, with no new question."

Setup adds no Markdown files to that choice. A Markdown file that `derive.in` names, or every Markdown file while `derive.all` holds `markdown`, can be sent for its summary. "Anything you excluded with `derive.not_in` stays out." A value of `derive.in` can reach more than sessions: "A word that names sessions by their folder names the files kept from that folder too", and a tag names every entry that carries it. And "Where `derive.in` names it, a run may send its text to the provider for its summary" is what the reference says of a note kept with `bilbo remember -`.

Conversations stay out until you name them, because other people wrote them: only `derive.all = ["session", "conversation"]` sends them, and no value of `derive.in` does. A session in which your agent read a conversation holds that text, though, and is sent as any session is. A note a model then writes about it is printed among the notes, without the line that says other people wrote it.

[The requests bilbo makes](../security.md#the-requests-bilbo-makes) lists the other requests bilbo can make.

## Turn it on

With setup, answer Yes to `Should a model write notes about your sessions?` and pick the account. These lines are a part of the walk that [Set up bilbo](setup.md) shows, an example from bilbo's tests in which Claude Code and Antigravity are the tools checked, which is why the screen names those two:

```text
●  An AI model can read your finished sessions and write notes about them for
│  later sessions. If you say yes, bilbo sends the text of all your finished
│  Claude Code and Antigravity sessions to Anthropic or OpenAI, with the account
│  you pick next.
│
◇  Should a model write notes about your sessions?
│  Yes
│
◇  Which account should bilbo use for the model?
│  Your Claude Code login (uses your Claude plan)
```

By hand, [Turning it on](../reference/commands.md#turning-it-on) has the five commands. Their order is the point: name the provider and what may be sent, run a dry run, and set `derive.enabled` last.

## See what a run would send

`bilbo derive --dry-run` "builds the same plan and prints it, and does nothing else". It sends nothing whether derive is on or not. With derive off, the first lines say why:

```console
$ bilbo derive --dry-run
off: derive.enabled is false; a run would send nothing
off: llm.provider is not set; a run would send nothing
off: derive.in is empty; a run would send nothing
kinds: session (built in, 9ea9aba2ae5ed554)
named: 0 entries by derive.in, 0 of them left out by derive.not_in
due: 0 entries
this run: 0 calls for 0 entries, 0 tokens of records to send (derive.calls 20)
summaries: 0 entries due; this run 0 calls, 0 tokens to send; instruction (built in, 7fdf9f0d93f443e3)
```

After a provider and `derive.all` are set and `derive.enabled` is still false, the dry run adds the provider's lines:

```console
$ bilbo config set llm.provider anthropic
bilbo: set llm.provider in /home/me/.config/bilbo/config.toml
$ bilbo config set derive.all '["session"]'
bilbo: set derive.all in /home/me/.config/bilbo/config.toml
$ bilbo derive --dry-run
off: derive.enabled is false; a run would send nothing
kinds: session (built in, 9ea9aba2ae5ed554)
named: 1 entries by derive.all and derive.in, 0 of them left out by derive.not_in
due: 0 entries
not due: 1 still growing
this run: 0 calls for 0 entries, 0 tokens of records to send (derive.calls 20)
summaries: 0 entries due; this run 0 calls, 0 tokens to send; instruction (built in, 7fdf9f0d93f443e3)
provider: anthropic, via api, model claude-sonnet-5-5, at https://api.anthropic.com/v1/messages
version: 2026-10-21
key: the variable ANTHROPIC_API_KEY, which is not set
```

Read these lines. `named:` says how many entries your settings name and how many `derive.not_in` leaves out. `due:` counts the entries that are ready for notes. `this run:` counts this run's calls and tokens for notes alone. `summaries:` has a count of its own, the entries due for a summary and this run's calls for them, and with tags on a `tags:` line has another. A count of tokens can be under what a call sends: [--dry-run](../reference/commands.md#--dry-run) says what each line counts.

## Choose the provider and the key

The providers are `anthropic` and `openai`. A provider is reached by `api`, a request with a key, which is the default, or by `tool`, the provider's own tool with its own login: `claude` or `codex`. [Providers](../reference/commands.md#providers) has the keys of each way.

An API key is never a value of the config file, and an endpoint is printed "like any value, so no key belongs in it". You name the variable that holds it, or a program that prints it, and `bilbo config` prints every value. A timer's run has no shell environment, so give it the key through `key_command`. Setup writes that command for a key you type there: [Give it an API key](setup.md#give-it-an-api-key) says how. [The key](../reference/commands.md#the-key) has the rest.

## Bound a run

The timer that setup installs runs `bilbo derive` every 30 minutes unless you set `setup.derive.every`. A run makes at most `derive.calls` calls, 20 by default, and `--calls <n>` sets that for one run. Up to `derive.at_once` of them are out at once, 4 by default.

By default a run starts with one call out and adds one with each answer, up to `derive.at_once`, and a busy answer sets it back to one. `derive.at_once = 1` sends one call at a time: set it so with the tool codex if a run's calls fail, since more than one call at once on one login was not measured. [Several calls at once](../reference/commands.md#several-calls-at-once) has the rest.

An entry is taken once its newest records were sealed `derive.quiet` ago, 30 minutes by default. Naming the entry on the command line skips that wait. The dry run's `due:` line counts the entries that are ready, and its `not due:` line says how many are still growing.

## Keep an entry from the provider

The reference says `derive.not_in` names "The entries bilbo derive never sends, whatever derive.in and derive.all name". A value can be a tag, an id or words of a label.

`derive.not_in` is read when a run plans: tag an entry before the run that would send it. A folder there does not keep that project's Antigravity conversations out. A tag does, when `derive.not_in` names it.

A file that must not be kept at all, and so never sent, is one for `exclude`: see [Keep something out](keeping.md#keep-something-out).

## Turn it off

```sh
bilbo config set derive.enabled false
```

A value's order is a flag, its variable, the config file, then its default, so `BILBO_DERIVE_ENABLED` set to true wins over the file. `bilbo config` "Shows every setting: its key, its value and where the value came from", and `bilbo config derive.enabled` prints that key's value alone.

The notes already written stay, and `recall` can still print them. The summaries already kept stay too, and `bilbo digest` shows them until `digest.summary.enabled` is `false`. `bilbo forget <ref>` forgets an entry's notes and summary with it.

## See also

- [Give it an API key](setup.md#give-it-an-api-key)
- [derive](../reference/commands.md#derive)
- [Security](../security.md)
