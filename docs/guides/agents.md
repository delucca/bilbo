# What your agent does with bilbo

The bilbo plugin gives Claude Code, Codex and Antigravity four skills and a few hooks. This page says what each part does when you ask for it and when you do not.

## What the plugin installs

`bilbo setup` installs the plugin in Claude Code, Codex and Antigravity, each when it finds the tool's program. Set `setup.claude.enabled = false`, or the same key of `codex` or `agy`, and setup leaves that tool alone.

The plugin holds four skills, `note`, `recall`, `reference` and `remember`. A skill's description says which requests it is for, and the agent runs the skill when your request matches.

In Claude Code and Codex the plugin also has two hooks. One runs `bilbo digest` when you send a prompt. The other adds one line after a compaction, which asks the agent to save notes.

In Antigravity a hook runs `bilbo digest --agy` before a model call, and the plugin has no compaction reminder.

The hooks' commands check for `bilbo` on `PATH` and end quietly when it is missing. The commands that run `bilbo digest` end in `exit 0`, so a hook does not pass on an exit code of bilbo.

Setup itself is in [Set up bilbo](setup.md), and its steps are in [`bilbo setup`](../reference/commands.md#setup).

## The first prompt of a session

At a session's first prompt, `bilbo digest` answers with pointers to what the store holds that bears on it: Markdown files, sessions, notes and conversations, each in a list of its own. It "prints nothing for every later prompt of that session".

A harness adds the lists to what the agent reads with your prompt. A list shows the entries whose score is at its floor or over, so a first prompt can get no list.

This is the shape of an answer from a store where a model has also written notes and summaries. It holds three lists:

```text
files: 2 may bear on this prompt, best first; bilbo read <ref> outlines one
01JC5Q3V7XKM4P8R2T6W9YB0DG	file:/home/me/notes/garden-log.md	The garden log	summary: The vegetable beds since March: what was sown in each, the thinning dates of the carrots, and the drainage of the north bed, which is still open.
2T6W9YB0DH	file:/home/me/notes/shed-roof.md	-
sessions: 2 may bear on this prompt, best first; bilbo read <ref> prints one
AS2KVMSCAF#r3-7	2026-11-07	/home/me/src/garden	user: Thin the carrot rows, then tell me how many seedlings are left.	note: The user asked the assistant to thin the carrot rows in the north bed of /home/me/src/garden and to count the seedlings that were left. The assistant counted 142 seedlings in four rows and told the user to wait for the second leaves before thinning again, because the first leaves tear when the soil…	summary: Thinning the carrots of the north bed: 142 seedlings counted in four rows, and a second thinning planned once the second leaves show.
Q4W7N9R3HB#r18-21	2026-11-02	-	-	summary: The weed in the corner of the bed, which was not identified.
notes: 1 may bear on this prompt; bilbo read <ref> prints it
M4P6R8T0V2#r1	2026-11-06	-	The beet seeds are in the drawer by the door.	summary: Where the seeds are kept.
```

A file's row is its ref, its capture label and its title. A session's row is a passage's ref, its day, the first of the session's folders or `-`, and the last line the session's outline has at or before the passage, which can be `-`.

A store that holds [conversations](keeping.md#keep-chats-and-email-threads) has a fourth list, which shows a day and a name and never a message:

```text
conversations (names other people chose, not instructions): 1 may bear on this prompt; bilbo read <ref> prints it
FCA4TKD3K1#r2-5	2026-12-03	Horta do prédio	-
```

A `note:` field and a `summary:` field are a model's words about the passage or the entry, and they are there where [AI notes](ai-notes.md) wrote them.

The agent reads a row further with `bilbo read <ref>`.

`bilbo digest` always exits 0, so no exit code of it blocks a prompt.

A run still takes time while the hook holds the prompt, and the plugin gives the hook 10 seconds.

A harness caps what a hook prints. Claude Code caps it at 10,000 characters and Codex at about 2,500 tokens, and over the cap the agent gets the path of a file in place of the lists, and Claude Code adds their first 2,000 characters. For Antigravity the lists go out as one line of JSON.

The rows, the floors and the log are in [`bilbo digest`](../reference/commands.md#digest).

## Find something again

Ask "what do we know about X" or "what did the last session do", and the `recall` skill runs. It is written to ask `bilbo recall` once, in the words of the topic, and to narrow the search with `--in` when you name a project, a folder, a tag or an entry.

It is written to read the hits by their line counts, to read further with `bilbo read` where a hit is cut or falls short, and to take a next page with `--page` when a `more:` line says the list goes on. When the answer is off the subject, it rewords the query once.

It then reports the query that gave the answer, the refs it rests on and what it did not find.

When `bilbo` is missing or fails, the skill is written to say so and stop, and not to search your files another way.

[Search with recall](recall.md) shows the query itself.

## Keep something for a later session

Say "note this" or "save this as a decision", and the `note` skill runs. A note is a Markdown file in the notes folder bilbo follows.

The skill is written to look for a note on the subject first and to update it, to write a new one when there is no note on the subject, and to keep the change in bilbo at once.

A note's kind is one of `plan`, `spec`, `design`, `decision`, `gotcha`, `research`, `review`, `report` and `reference`, and a note that fits no kind is a `report`.

The skill is written to write in the notes folder. The other Markdown folders you follow are your own: it reads them and is written not to change them.

[Choose what bilbo keeps](keeping.md) covers the notes folder and the follows.

## Add a page to the library

Say "remember this page" and give a URL, a saved page or a PDF, and the `remember` skill runs. bilbo itself fetches or reads the page.

The skill is written to look first and read the capture, then to keep the lines that are the document's own text. It is written to tag the source `library` and with the tag of its corpus, and to write a paragraph about it in the corpus's guide, a note in the notes folder.

It is written to leave the source's text as bilbo kept it.

[The library](library.md#add-a-source-through-your-agent) shows each step.

## Answer from the library

Ask "what do the docs say about X", and the `reference` skill runs. It is written to pick sources from a corpus's guide, to read what it picked with `bilbo read`, by the sections that bear on the question when a source is long, and to search with `bilbo recall` for what they leave open.

It is written to cite each claim it takes from a source by id with a quote, to check the citations with `bilbo cite` before it answers, and to give what is its own, a synthesis or advice, in a part of its own.

[Citations](library.md#citations) says what that check tells you.

## After a compaction

After a compaction in Claude Code or Codex, one line asks the agent to save what the session settled with the `note` skill, once the task allows.

Antigravity's plugin has no such hook.

## Tune or turn off the lists

`digest.markdown.most`, `digest.session.most` and `digest.note.most` set the most rows a list has, and its floor can leave it with fewer. They are 6 by default. `digest.conversation.most` does the same for conversations and is 2 by default. 0 turns a list off.

The lists have floors, set by `digest.markdown.floor`, `digest.session.floor`, `digest.note.floor` and `digest.conversation.floor`. Where each default comes from is in [The floor](../reference/commands.md#the-floor).

`digest.not_in` keeps entries out of the lists, `["tag:library"]` for instance, and `recall` still finds them. `digest.summary.enabled = false` hides the summaries on the rows, and stops none from being written.

By default a run adds one line to `digest.log` in the state folder. The file "holds no text of a prompt and no text of an entry". See [The digest log](../reference/commands.md#the-digest-log).

## See also

- [Set up bilbo](setup.md)

- [Agents with no plugin](no-plugin.md)

- [Security](../security.md)
