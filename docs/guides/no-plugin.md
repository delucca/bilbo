# Agents with no plugin

bilbo is a command-line program, so an agent that can run a command can use it, on the same machine or over SSH. This page shows how to do by hand what the plugin's prompt hook and its `recall` and `note` skills do. The plugin's two library skills and its reminder after a compaction have no section here, and the examples are the piped form, which is what a program gets.

## Before you start

Results go to standard output and diagnostics go to standard error, each line prefixed `bilbo: ` off a terminal.

The exit codes are 0 for success, 1 for refused, problems found or nothing matched, and 2 for a usage or config error. "`bilbo digest` is the one verb that always exits 0".

Running `bilbo setup` once on the machine is still worth it: its notes step and its two timer steps do not depend on a tool. A tool whose program is not on `PATH` is `skipped` while its key is at the default. On a Linux with no `systemctl`, or whose user manager is offline, the two timers are `skipped`, and the second field of the `refresh-timer` row of setup's output then says `skipped`.

If the shell your agent gets does not find `bilbo`, call it by its full path.

## Let the timer keep your notes

A folder bilbo follows as `markdown` needs no `remember`. Follow it once with `bilbo remember <folder> --kind markdown --follow`, or, at a terminal, check it in the folder list of `bilbo setup`, which shows its screens only to a person:

```console
$ bilbo remember /home/me/vault --kind markdown --follow
bilbo: saved the follow in /home/me/.config/bilbo/config.toml
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 6, raw bytes 162, stored bytes 453
```

`bilbo config follow` prints the follows with their kinds:

```console
$ bilbo config follow
[{ path = "/home/me/.claude/projects", kind = "session" }, { path = "/home/me/.codex/sessions", kind = "session" }, { path = "/home/me/.gemini/antigravity-cli/brain", kind = "session" }, { path = "/home/me/notes", kind = "markdown" }, { path = "/home/me/vault", kind = "markdown" }]
```

The timer that `bilbo setup` installs runs `bilbo refresh` every 10 minutes by default. It keeps what the folder gained or changed and brings the search index up to date in the same run.

"The interval is the time between the timer's starts, not a bound": a run that rebuilds the index takes minutes. With no timer, what a follow gained is kept only when you run `bilbo refresh` by hand, or `bilbo remember <target>` for one file or folder.

On macOS a timer's run is kept out of `~/Documents`, `~/Desktop`, `~/Downloads`, iCloud Drive and `/Volumes`, so a folder there that you follow by hand is not read by the timer's run until you give bilbo access in System Settings: see [Setup skipped a folder](../troubleshooting.md#setup-skipped-a-folder).

So you do not need a `bilbo remember <file>` after each note. It makes that file searchable now, and not at the timer's next run.

When you do run it, read what it says. Standard output is two lines of counts, with no line for each file it kept. Standard error names a file it refused, with the reason, and a file it moved to another label.

It exits 1 when a file was refused, when nothing was claimed under the target, and when the store or the index failed, among the cases the exit codes of [remember](../reference/commands.md#remember) list. Here a Markdown file that is not UTF-8 is refused:

```console
$ bilbo remember /home/me/inbox
bilbo: refused /home/me/inbox/broken.md: not UTF-8 (byte 7)
new 1, appended 0, new generation 0, unchanged 0, refused 1
records 6, raw bytes 126, stored bytes 428
```

The counts say `refused 1`, and the exit code is 1. So do not send its output to `/dev/null`: check the exit code and keep standard error.

## Recall before every task

What the plugin's hook does for the tools it knows, you can do by hand: hand `bilbo digest` the task as one JSON object on standard input, with `session_id` and `prompt`, both text that is not empty.

```console
$ echo '{"session_id":"task-0001","prompt":"Order the greenhouse glass before the supplier closes for the winter"}' | bilbo digest
files: 1 may bear on this prompt; bilbo read <ref> outlines it
7H2D4F6GRN	file:/home/me/vault/projects/greenhouse/order.md	Greenhouse order
```

The answer is one list for each kind that has a row, in the order files, sessions, notes and conversations, with the fields of a row apart by tabs.

A row of the files' list is the ref, the capture label and the title. The label is `file:` and the path for a file, and `url:` or `doc:` and no path for a page.

A session's row is a passage's ref, its day, the session's folder or `-`, and a line of its outline. A note's row is its ref, a day, `-`, and the start of the note. `bilbo read <ref>` reads one.

It answers an id once. "A session is marked when its first prompt is seen", whatever that prompt got, and a prompt whose session was marked prints nothing. So give each task a new id. The same line again prints nothing:

```console
$ echo '{"session_id":"task-0001","prompt":"Order the greenhouse glass before the supplier closes for the winter"}' | bilbo digest
```

`bilbo digest` "always exits 0", so the exit code tells you nothing: go by standard output, and by standard error for what went wrong. The code also says nothing of how long a run took, so give the call a timeout, as the plugin's hooks do with 10 seconds.

It can come back empty. A list shows an entry when its score is at the list's floor or over, so a prompt that shares few words with what is kept can get no list. A score also moves with how much of a kind the store keeps, so a floor fits a store of about one size.

By default a run adds a line to `digest.log` in the state folder, which is `$XDG_STATE_HOME/bilbo`, else `~/.local/state/bilbo`, unless you set `paths.state` ([Folders](../reference/configuration.md#folders)). [The digest log](../reference/commands.md#the-digest-log) has its words and fields. The sessions' and the notes' floors are starting points: set them by the log.

```console
$ cat /home/me/.local/state/bilbo/digest.log
d1	1796412423	listed	task-0001	1	current	markdown	8	01JC5Q3V7XKM4P8R7H2D4F6GRN=11.758612	-	-	session	12	-	-	-	note	8	-	-	-
d1	1796412423	later	task-0001	0	-
d1	1796412423	floor	task-0002	1	current	markdown	8	-	01JC5Q3V7XKM4P8R7H2D4F6GRN=1.9576184,01JC5Q3V7XKM4P8R2T6W9YB0DG=1.2257293	-	session	12	-	-	-	note	8	-	-	-
```

The first line says `listed`: the files' list, with a floor of 8, listed one entry at a score of 11.758612. The second, `later`, is the same id's second call.

**A run that gives up spends its id.** When another bilbo is writing the store, a first prompt waits up to `digest.wait`, one second by default, and when the store is still held then it prints nothing and says `another bilbo is writing the store` on standard error. "The session is marked all the same." So an agent that reads that line calls again with a new id: the same id prints nothing.

Build the JSON with something that escapes the text, since a prompt can hold a quote or a line feed, and hand it over with `printf '%s\n' "$json" | bilbo digest`: a shell's `echo` can turn a backslash sequence in the text into another character, and then the prompt is another text, or the input is no JSON object and `bilbo digest` prints nothing and exits 0. An input that is not a JSON object is no prompt, and standard error says why. The prompt is searched by its first `digest.query` characters, 2,000 by default.

`digest.sessions` in the state folder gains a line for each session, grows without a bound and can be deleted at any time, and a session whose line is gone is treated as new at its next prompt. The id you hand is written into `digest.sessions` and `digest.log`, so keep private text out of it.

## Search, and keep standard error

`bilbo recall <words>` prints the hits on standard output and what the search did on standard error. To read the hits in a program, see [Read a hit](recall.md#read-a-hit). If your agent has stopped calling `recall` because it trusts `ls` and `rg`, [When recall beats grep](recall.md#when-recall-beats-grep) is for it.

```console
$ bilbo recall what did we decide about the greenhouse glass
bilbo: searched 35 entries
=== 7H2D4F6GRN#r1-6	8 lines	file:/home/me/vault/projects/greenhouse/order.md
---
id: 01JC5Q3V7XKM4P8R7H2D4F6GRN
---

# Greenhouse order

The glass for the greenhouse must be ordered before 15 January, or the supplier closes for the winter.

```

Two endings look alike when you drop standard error: the exit code is 1 and standard output is empty. This table says what standard error ends with, what happened, and what to do:

| Standard error ends with | What happened | What to do |
|---|---|---|
| `nothing matched` | The search found no hit, or an `--in` value named no entry and nothing was ranked. | Read the lines above it: a line `--in '<value>' names no entry`, or a line about the index, can say why. Reword when no line says why. |
| `another bilbo is writing the store` | The search waited `store.wait`, 10 seconds by default, and did not search. | Run it again. |

A third line to know is `waiting for another bilbo to finish writing the store`. It is a notice, and hits can still follow it.

Here no entry holds the word or a term near it, and the search ends with `nothing matched`:

```console
$ bilbo recall zeppelin
bilbo: searched 35 entries
bilbo: nothing matched
```

There is no `--limit`. bilbo refuses it with exit 2:

```console
$ bilbo recall --limit 3 glass
bilbo: unknown option '--limit'
bilbo: usage: bilbo recall <query>... [--in <label>]... [--kind <kind>]...
bilbo:        [--budget <tokens>] [--page <n>]
bilbo: see 'bilbo recall --help'
```

`--budget <tokens>` and `--page <n>` take its place, and `--budget` does not cap the whole answer: [Bound the answer](recall.md#bound-the-answer) says how.

## Find the file behind a hit

The header of a Markdown file's hit holds the path the file was last kept under, after `file:`. A page's has `url:<url>` or `doc:<name>` there. The header of a session's hit holds no path.

For any hit, `bilbo read` of the ref without its `#` part prints the entry's labels. The first, marked `(capture)`, is the one a Markdown file's header holds:

```console
$ bilbo read 7H2D4F6GRN
bilbo:01JC5Q3V7XKM4P8R7H2D4F6GRN
kind: markdown
label: file:/home/me/vault/projects/greenhouse/order.md (capture)
captured: 2026-12-04 19:27 UTC
records: 6
generation: 1
outline:
#r1-3 frontmatter
#r4-6 Greenhouse order
end: #r1-6 of 6 records
```

Drop the `#r...` part of the ref: a read of a record range prints no label.

An entry that was not kept from a file has no path there. A note with no file has `note:<id>`, and a page has `url:<url>` or `doc:<name>`. A session file can be kept under another file's label ([Packed sessions](../reference/commands.md#packed-sessions)).

A file's row of `bilbo digest` carries the label already.

## Check that a file is kept

This check is quick and can be wrong both ways, so read it as a hint and not as proof. Give a word the file holds, since with another word there may be no hit, and it is a hit's header that confirms it.

```sh
resolved=$(realpath /home/me/vault/projects/greenhouse/order.md) || exit 1
bilbo recall --in "file:$resolved" glass
```

The first command must succeed, which is what `|| exit 1` sees to: with no path the scope would be `file:`, which names the entries kept from a file, and the search could print a hit and exit 0.

Read the `--in` line on standard error, not the exit code. `--in kept 1 entry` says that one entry has a label that holds the words of that path. The hit follows the lines below:

```console
$ bilbo recall --in "file:/home/me/vault/projects/greenhouse/order.md" glass
bilbo: searched 35 entries
bilbo: --in kept 1 entry and left out none of the best 1
```

That line is printed also when the word is not in the file, and the run can then end `nothing matched` with exit 1:

```console
$ bilbo recall --in "file:/home/me/vault/projects/greenhouse/order.md" zeppelin
bilbo: searched 35 entries
bilbo: --in kept 1 entry
bilbo: nothing matched
```

It is not proof that the path is kept. `--in` reads the value as the words of a label, folded and stemmed, next to each other and in order, so it also counts another entry whose label holds the same words, a file whose name differs in a word's ending, for instance. With `orders.md` kept beside `order.md`, the same command says `--in kept 2 entries`, and the hit follows:

```console
$ bilbo remember /home/me/vault
new 1, appended 0, new generation 0, unchanged 1, refused 0
records 3, raw bytes 49, stored bytes 371
$ bilbo recall --in "file:/home/me/vault/projects/greenhouse/order.md" glass
bilbo: searched 37 entries
bilbo: --in kept 2 entries and left out none of the best 1
```

To be sure, read the hit's header: after the count of lines it holds `file:<path>`, the path that entry was kept from.

This check is for a Markdown file: a session file can be kept under another file's label ([Packed sessions](../reference/commands.md#packed-sessions)).

`--in '<value>' names no entry` says that no label the index knows holds those words, and that nothing is searched. It is not proof that the file is not kept. Here are some reasons.

The path you gave may not be the resolved one. bilbo keeps a file under its resolved path, which `realpath` prints, so a link to the followed folder, `/home/me/vlink` here, gives that answer for a file that is kept:

```console
$ realpath /home/me/vlink/projects/greenhouse/order.md
/home/me/vault/projects/greenhouse/order.md
$ bilbo recall --in "file:/home/me/vlink/projects/greenhouse/order.md" glass
bilbo: --in 'file:/home/me/vlink/projects/greenhouse/order.md' names no entry
bilbo: nothing matched
```

On macOS `/tmp` and `/var` are symbolic links, so a path under them needs `realpath` too.

The value may be of more than 64 words: "a value of more than 64 words names no entry".

An index that cannot be compared with the store's catalog "can name fewer entries than it should", which standard error then says. An index behind the store can also miss a file kept since, and standard error says by how many entries it is behind.

The check does not tell whether the file's latest lines are kept: what was written after the last pass is kept at the next one.

## Write a note

An agent with no `note` skill can write a Markdown file in a folder bilbo follows as Markdown. The timer keeps it, and you can edit it later.

`bilbo config setup.notes` prints the notes folder that `bilbo setup` makes and follows by default: write there when `bilbo config follow` lists it with the kind `markdown`.

Or pipe a text into `bilbo remember -`. Each call is a new entry, and "A note kept this way cannot be changed". Where AI notes are on and `derive.in` names it, its text can be sent to the provider for a summary ([AI notes](ai-notes.md)):

```console
$ echo 'The spare felt for the shed roof is on the top shelf.' | bilbo remember - --tag garden
bilbo: kept the note as 01M918CE3WQYS1FZ28QNX4MFNQ
bilbo: tagged 1 entry
bilbo: tag:garden is new
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 1, raw bytes 81, stored bytes 335
```

## What you do not get

- `remember` has no line for each file it kept.
- `recall`'s header has no date, and a path for a Markdown file alone.
- Your agent gets no digest unless it runs `bilbo digest` itself: the plugin's hooks are written for Claude Code, Codex and Antigravity.
- No reminder tells your agent to save notes after a compaction: the plugin's reminder is a `SessionStart` hook with the matcher `compact`.

## See also

- [Search with recall](recall.md)
- [Choose what bilbo keeps](keeping.md)
- [digest in the commands reference](../reference/commands.md#digest)
- [Troubleshooting](../troubleshooting.md)
