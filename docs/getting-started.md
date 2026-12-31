# Getting started

This tutorial takes you from a bilbo install to an agent that finds an earlier session: you set bilbo up, keep a note, find it again and see your agent use it.

You need bilbo installed ([Install](install.md)), and Claude Code, Codex or Antigravity for the agent steps.

The examples use a made-up garden of sessions and notes, and yours show your own; the output of `bilbo setup` is an example from bilbo's tests, not from the garden.

## 1. Install bilbo

Install bilbo with the steps in [Install](install.md). Then check it:

```console
$ bilbo --version
bilbo <version>
```

## 2. Run setup

```sh
bilbo setup
```

Run by a person at a terminal, `bilbo setup` shows screens, and it "saves and installs nothing until you answer Yes".

It asks which tools to work with, whether to search your own notes and which folders, and whether a model should write notes about your sessions, each when it is not decided yet. The model's question is yours to answer: [AI notes](guides/ai-notes.md) says what a Yes sends.

After the Yes it sees to the notes folder your agents write in, to the plugin in each tool it works with and to two timers, one that runs `bilbo refresh` and one that runs `bilbo derive`.

This is an example of the report from bilbo's tests, for a machine where Claude Code is the one tool found and an API key was given:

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

Your report follows your machine and your answers. A run adds an `API key` line before `AI notes` when it asked for a key. `◆` means done: bilbo changed something, and `○` means nothing there.

[Set up bilbo](guides/setup.md) walks through the questions.

## 3. Keep something

The timer setup installed runs `bilbo refresh` every 10 minutes by default, which keeps what your follows gained or changed. You can run it yourself:

```console
$ bilbo refresh
bilbo: skipped /home/me/.codex/sessions: no such file or folder
bilbo: skipped /home/me/.gemini/antigravity-cli/brain: no such file or folder
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 4, raw bytes 2687, stored bytes 1103
```

A default follow whose folder is not on the machine is skipped with one line at each pass: here two. The first count line counts the entries by outcome, and the second what was kept of them.

A note with no file comes from standard input:

```console
$ echo 'The spare felt for the shed roof is on the top shelf.' | bilbo remember - --tag garden
bilbo: kept the note as 01M918CE3WQYS1FZ28QNX4MFNQ
bilbo: tagged 1 entry
bilbo: tag:garden is new
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 1, raw bytes 81, stored bytes 335
```

`kept the note as <id>` is on standard error, and `--tag garden` declared the tag for the new entry.

## 4. Find it again

The garden's notes folder and vault are followed as well, which is why the store holds 35 entries and a file about the shed roof. [Choose what bilbo keeps](guides/keeping.md#follow-a-folder) shows how to follow a folder.

`bilbo recall` searches what bilbo keeps. "With no `--in` everything is searched", so the first search needs no folder:

```console
$ bilbo recall felt shed roof
bilbo: searched 35 entries
=== 5N3K8QW1ZX#r1-6	8 lines	file:/home/me/notes/shed-roof.md
---
id: 01JC5Q3V7XKM4P8R5N3K8QW1ZX
---

# The shed roof

The felt on the shed roof leaks at the ridge. Two sheets are enough to patch it.

=== 28QNX4MFNQ#r1	2 lines	note
2026-12-04
The spare felt for the shed roof is on the top shelf.
```

A hit is a header and the lines it counts: "After the header come exactly as many lines as it says." The header holds the hit's ref after `=== `. Here the chunk of a file comes first and the note after it: after the count of lines, the file's header has its path and the note's has `note`. `searched 35 entries` is on standard error and counts the entries of the index.

A note's first line says what it was written from. A note kept with no file has the day it was kept, here `2026-12-04`.

`--kind session` searches entries of that kind, so a session is found this way:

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

A session's hit opens with a line that says when the session started.

## 5. Read further

A hit's ref is what `bilbo read` takes, so the ref of a hit above works. A session is also named by the id its tool gave it, here its file's name without `.jsonl`, and `read` takes that id's first 8 characters or more:

```console
$ bilbo read 8f2b6d4e
bilbo:01M918CD2821B5RVRRRK5DC889
kind: session
label: file:/home/me/.claude/projects/-home-me-src-garden/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl (capture)
label: /home/me/src/garden
captured: 2026-12-04 19:27 UTC
started: 2026-11-07 08:01 UTC
records: 4
generation: 1
outline:
#r1 user: Thin the carrot rows in the north bed, then tell me how many seedlings are left.
end: #r1-4 of 4 records
```

With no record range, `read` prints what it knows of the entry and an outline, each line after the locator that reads it. The capture label, marked `(capture)`, is the one `remember` finds the file again by.

With a range it prints the records:

```console
$ bilbo read 8f2b6d4e#r1-4
#r1 user: Thin the carrot rows in the north bed, then tell me how many seedlings are left.
#r2 assistant: I'll count the rows first.
tool_use Bash:
command: wc -l beds/north.csv
description: Count the rows
#r3 tool_result Bash:
42 beds/north.csv
#r4 assistant: Thinned the north bed from 42 carrots to 30. Thin again once the second leaves show.
end: #r1-4 of 4 records
```

The last line is bilbo's own: here `end:`, or `more:` with the next command when records are left. [Commands](reference/commands.md#read) has the rest.

## 6. See your agent use it

Start a new session in Claude Code, Codex or Antigravity. At its first prompt the plugin's hook runs `bilbo digest`, which can hand the agent lists of what bilbo keeps that bears on it, and "prints nothing for every later prompt of that session".

Ask "what do we know about the carrot rows?" and the `recall` skill searches and reads further. Say "note this" and the `note` skill writes a Markdown file in the notes folder.

This is what `bilbo digest` printed for a first prompt about the greenhouse:

```console
$ echo '{"session_id":"task-0001","prompt":"Order the greenhouse glass before the supplier closes for the winter"}' | bilbo digest
files: 1 may bear on this prompt; bilbo read <ref> outlines it
7H2D4F6GRN	file:/home/me/vault/projects/greenhouse/order.md	Greenhouse order
```

A list holds an entry when its score is at the list's floor or over, so a first prompt can get no list.

## Where next

- [Search with recall](guides/recall.md): search well
- [Choose what bilbo keeps](guides/keeping.md): follow another folder
- [What your agent does with bilbo](guides/agents.md): the plugin's hook and skills
- [The library](guides/library.md): keep a page as a source and check citations
- [AI notes](guides/ai-notes.md): let a model write notes about finished sessions
- [Troubleshooting](troubleshooting.md): find a message, then its cause
