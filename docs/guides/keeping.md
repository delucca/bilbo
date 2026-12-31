# Choose what bilbo keeps

bilbo keeps what its follows name, and what you hand it. This page shows how to follow a folder, keep something now, tag it, and take it out of `recall`.

## What bilbo keeps by default

While your config file declares no `follow`, the default follows are the sessions folders of Claude Code, Codex and Antigravity. `bilbo config follow` prints the follows a run keeps.

`bilbo setup` follows the notes folder your agents write in, and the folders you checked.

The timer that setup installs runs `bilbo refresh` every `setup.refresh.every`, which is 10 minutes unless you set it, and a run keeps what each follow gained or changed.

Here `bilbo config follow` prints the three default follows and two Markdown folders that were followed after them:

```console
$ bilbo config follow
[{ path = "/home/me/.claude/projects", kind = "session" }, { path = "/home/me/.codex/sessions", kind = "session" }, { path = "/home/me/.gemini/antigravity-cli/brain", kind = "session" }, { path = "/home/me/notes", kind = "markdown" }, { path = "/home/me/vault", kind = "markdown" }]
```

A `session` follow claims the tools' session files, and a `markdown` follow claims `.md` files. A `conversation` follow claims the files of [exported chats](#keep-chats-and-email-threads).

A walk skips the hidden names and the symbolic links it finds. A file or folder you name yourself is taken as given, hidden or a link, except a hidden conversation file, which is never kept, and a `session` walk has one exception that the reference gives, in [What the walk skips](../reference/commands.md#what-the-walk-skips).

## Follow a folder

`bilbo remember <folder> --kind markdown --follow` keeps the folder now and saves it as a `[[follow]]` table at the end of your config file.

```console
$ bilbo remember /home/me/notes --kind markdown --follow
bilbo: saved the follow in /home/me/.config/bilbo/config.toml, after the default follows it would replace
new 32, appended 0, new generation 0, unchanged 0, refused 0
records 206, raw bytes 4392, stored bytes 13687
```

Once a file declares a follow, the default follows no longer apply, so the first `--follow` writes them first. The line `after the default follows it would replace` says so.

A config file that is read-only, a Nix-managed one for instance, is not written: the run exits 2 and prints the lines to add.

`bilbo setup --ask` is the other way to add or drop a notes folder. See [Set up bilbo](setup.md).

On macOS the timer's run is kept out of `~/Documents`, `~/Desktop`, `~/Downloads`, iCloud Drive and `/Volumes`. Move the folder, or give bilbo access in System Settings and follow it by hand.

## Keep chats and email threads

bilbo can keep group chats, channels and email threads. It connects to no service: another program writes one file for each conversation, in the format of [Conversation files](../reference/conversation-files.md), and bilbo follows the folder:

```console
$ bilbo remember /home/me/conversations --kind conversation --follow
```

Use this command and not a `[[follow]]` table written by hand, because a config file with one follow drops the default ones, and the command writes those first. `bilbo config follow` shows the result.

`recall` prints conversations last, each marked as other people's words. `digest` lists them by day and name. `bilbo derive` sends them to no provider unless you name the kind in `derive.all`. What `recall` or `read` prints goes where your agent's context goes.

The people in a chat did not ask to be kept. What bilbo has kept stays in its store, also after `bilbo forget`, so choose which chats you export.

## Keep something now

`bilbo remember <file|folder>` keeps the file or folder you give it, and run again it "keeps only what is new".

```console
$ bilbo remember /home/me/notes/compost.md
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 6, raw bytes 89, stored bytes 404
```

The first line counts what the run did with each file. A file is `new` when no entry has its capture label yet and none holds the file's `id`, `appended` when the earlier bytes are unchanged and the file gained records, and a `new generation` when an earlier record changed, the file shrank, or the file is gone from a follow. It is `unchanged` when there is nothing to keep, and a file that was only renamed is `unchanged` too when its `id` names its entry: "A file with no usable `id` that moved is a new entry." It is `refused` when bilbo names it on stderr with its reason.

The second line counts records, raw bytes and stored bytes. Raw bytes are the input bytes kept, and stored bytes are what the store grew by.

It exits 1 when a file was refused or nothing was claimed under the target, among the cases the reference lists in [`bilbo remember`](../reference/commands.md#remember).

The run also brings the search index up to date before it ends, so `recall` can find what it kept. When the search index could not be updated, the run says so and exits 1.

## Keep a note with no file

`bilbo remember -` keeps what it reads from standard input as a note, and each call is a new entry. Where `derive.in` names it, a `bilbo derive` run may send its text to the provider for its summary: see [AI notes](ai-notes.md).

```console
$ echo 'The spare felt for the shed roof is on the top shelf.' | bilbo remember - --tag garden
bilbo: kept the note as 01M918CE3WQYS1FZ28QNX4MFNQ
bilbo: tagged 1 entry
bilbo: tag:garden is new
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 1, raw bytes 81, stored bytes 335
```

`bilbo remember --edit` opens the editor that `remember.editor` names, which is `$VISUAL`, else `$EDITOR`, by default. A bare `bilbo remember` asks what to keep when a person is at the terminal.

A note kept this way cannot be changed: `bilbo forget` takes it out of `recall`, and a note you will want to edit is a Markdown file in a followed folder.

## Tag what you keep

`--tag <tag>` on `remember` declares a tag for the entries the run keeps under the target. A tag is parts of the letters `a` to `z` and digits joined by single hyphens, such as `rust` or `carpentry-docs`.

`bilbo tag` lists the tags with how many entries carry each and how many of each kind. `bilbo tag tag:<name>` lists the entries of one, and `bilbo tag <ref> --add <tag> --remove <other-tag>` changes the tags of an entry.

```console
$ bilbo tag
tag:garden	1 entries	note 1
```

```console
$ bilbo tag 5N3K8QW1ZX --add garden
changed 1, unchanged 0
```

`bilbo recall --in tag:<name> <words>` searches the entries that carry that tag. See [Search with recall](recall.md).

A typo makes a tag: a tag no entry carried before the run is said on stderr, as `tag:<name> is new`.

## When a file changes or goes

A file whose earlier bytes are unchanged and that gained records is appended. A file whose earlier text changed gets a new generation, and the older generation stays readable with `bilbo read <id>#g<n>`.

A `session` or a `conversation` file that is gone leaves its entry as it was: the entry stays, in `recall` too.

A `markdown` file that is gone from a followed folder can be withdrawn at a later pass over the follows, and then `recall` no longer gives it. "A follow withdraws only when it kept or found unchanged at least one of its files in that pass", so the last note of a folder can stay in `recall` after you delete it, and `bilbo forget` takes it out.

A subfolder on a disk that is not mounted can look empty, and its notes can leave `recall` until it is back.

A note whose frontmatter carries a valid `id` moves with its file when you rename it or move it within what you follow. A note with no usable `id` that moved is a new entry.

The reference lists the cases in [A file that is gone](../reference/commands.md#a-file-that-is-gone).

Here a note was moved out of the followed folder, and the next `bilbo refresh` withdrew it. The `withdrew` line says which generation holds what it kept, and `new generation 1` counts it:

```console
$ mv /home/me/notes/compost.md /home/me/elsewhere/
$ bilbo refresh
bilbo: skipped /home/me/.codex/sessions: no such file or folder
bilbo: skipped /home/me/.gemini/antigravity-cli/brain: no such file or folder
bilbo: withdrew /home/me/notes/compost.md: its file is gone; bilbo read 01JC5Q3V7XKM4P8R3C0MP0ST7A#g1 prints the outline of what it held
new 0, appended 0, new generation 1, unchanged 34, refused 0
records 0, raw bytes 0, stored bytes 86
```

The two `skipped` lines are default follows whose folders are not on this machine.

## Take something out of recall

`bilbo forget <ref>` takes an entry out of `recall`, with what belongs to it, such as a session's subagents and the notes `bilbo derive` wrote of it.

Forgetting hides an entry from `recall`. "Nothing is taken out of the store": the entry keeps its id, its tags and every generation it had, and `bilbo read <id>#g<n>` still prints an earlier generation.

```console
$ bilbo forget 5N3K8QW1ZX
bilbo: forgot 01JC5Q3V7XKM4P8R5N3K8QW1ZX: its label was file:/home/me/notes/shed-roof.md; bilbo read 01JC5Q3V7XKM4P8R5N3K8QW1ZX#g1 prints the outline of what it held
forgotten 1, belonging 0, unchanged 0
```

The entry's file is left where it is, and a later pass over the follows passes it over:

```console
$ bilbo refresh
bilbo: skipped /home/me/.codex/sessions: no such file or folder
bilbo: skipped /home/me/.gemini/antigravity-cli/brain: no such file or folder
bilbo: passed over /home/me/notes/shed-roof.md: its entry 01JC5Q3V7XKM4P8R5N3K8QW1ZX was forgotten; bilbo remember /home/me/notes/shed-roof.md keeps it again
new 0, appended 0, new generation 0, unchanged 34, refused 0
records 0, raw bytes 0, stored bytes 0
```

`bilbo remember <file>`, with that file itself as its target, is the way back.

## Keep something out

`exclude` in the config names what bilbo never keeps and `bilbo derive` never sends: a file, a folder with all under it, or each Markdown file and saved page whose frontmatter field holds one of the values.

```toml
[[exclude]]
path = "/home/me/notes/private"

[[exclude]]
field = "sensitivity"
values = ["restricted"]
```

The next pass over the follows keeps none of those files and forgets what was kept of them, as [Take something out of recall](#take-something-out-of-recall) says. Here both rules were added after the three notes of a followed folder had been kept:

```console
$ bilbo refresh
bilbo: excluded /home/me/notes/health.md: exclude names the field sensitivity with the value restricted
bilbo: excluded /home/me/notes/private/walnut.md: exclude names the path /home/me/notes/private
bilbo: forgot /home/me/notes/private/walnut.md: exclude names the path /home/me/notes/private; once no rule names it, bilbo remember /home/me/notes/private/walnut.md keeps it again
bilbo: forgot /home/me/notes/health.md: exclude names the field sensitivity with the value restricted; once no rule names it, bilbo remember /home/me/notes/health.md keeps it again
new 0, appended 0, new generation 0, unchanged 1, refused 0
records 0, raw bytes 0, stored bytes 0
```

Each later pass says the `excluded` lines again, so a rule that names more than you meant stays in sight. Taking a rule out brings nothing back by itself: `bilbo remember <path>` keeps a forgotten file again.

A rule judges files. A session in which an agent read such a file holds its text, and is kept and can be sent like any session, and what the store already held stays in it. The reference lists the rest of what a rule does not reach in [What exclude leaves out](../reference/commands.md#what-exclude-leaves-out).

## See also

- [Set up bilbo](setup.md)

- [Search with recall](recall.md)

- [`bilbo remember`](../reference/commands.md#remember)

- [`bilbo forget`](../reference/commands.md#forget)

- [Keeping something out](../security.md#keeping-something-out)
