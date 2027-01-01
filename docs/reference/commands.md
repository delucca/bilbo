# Commands

## Every verb

Results go to standard output; diagnostics go to standard error, each line prefixed `bilbo: ` off a terminal.

### At a terminal

When a stream is a terminal and no agent runs bilbo, bilbo writes that stream for a person. A diagnostic keeps its words and gets a mark in place of `bilbo: `, colour, a home path from `~`, and lines wrapped at the window. A result is drawn for a person: a summary in place of the count lines, a table in place of tab-separated rows; each verb's "Output" gives the piped form, which a pipe and a file always get. Messages and summaries wrap at the window, and a person's view shortens a path to `~`. The terminal view adds no cut and no wrap of its own to a record (a hit, a page, a row of the digest): it is as the verb made it, and a verb's own rules can already cut it (`recall`'s budget writes `cut` in the hit's header; `read --budget` ends a page with its trailer line; `digest` shortens a note's field to `digest.note.width`). On an agent's terminal bilbo prints the piped form, with control characters in kept text and in a file's name shown escaped; that is not byte for byte a pipe's. An agent is any of `AI_AGENT`, `CLAUDE_CODE_CHILD_SESSION`, `CODEX_THREAD_ID`, `CODEX_CI` and `ANTIGRAVITY_AGENT` set to a non-empty value.

| Mark | It says |
|---|---|
| `■` | it failed |
| `▲` | it ran, and something needs your attention |
| `◆` | done: bilbo changed something |
| `◇` | nothing to do: it was already so |
| `○` | nothing there |
| `●` | a note |

A command to type is cyan. `bilbo remember <file|folder>`, a page, `refresh`, `reindex` and `derive` show one line of what they are doing once they have worked for `terminal.spin_after`. They show it only to a person at the terminal: standard input and standard error are the same terminal, `TERM` names one that can draw, and no agent runs bilbo. `remember -`, `remember --edit` and the other verbs show none. A `bilbo setup` that asks its questions shows what it is doing at once, with no wait; steps that belong together can share a line. The line goes when the run ends. A Ctrl-C ends the run first: its last frame and `^C` stay on the line, and where the shell's prompt starts is the shell's to say. bilbo draws a frame and asks in sentences only in `bilbo setup` and a bare `bilbo remember`.

For example, the line reads `indexing: 1,204 chunks` or `asking the model: 3 calls made`. While `derive.at_once` is over 1 that line also says how many calls wait for an answer: `asking the model: 3 calls made, 2 out`, or `asking the model: 2 out` before a call has returned. A page shows two lines more: `fetching <url>` while a URL is fetched, and `reading the PDF` while the program reads one; a look and the keep of a saved page show the second, and a keep of a capture's lines shows the index's line alone. A file or folder chosen at the bare `remember` prompt starts its line after the rail has closed, so the time spent answering does not count toward the wait. `derive --dry-run` shows only `planning`. A notice said meanwhile stands above the line. [Output](../output.md) says the rules in full, and its limits.

### What stderr holds

A diagnostic written in both views has the same words in a pipe and at a terminal; the exceptions are three paths that stop part way, `remember <path>`, `refresh` and the pass run again at a close: the refusals they had counted before they stopped are said to a person only, before the failure. A person's rendering adds a mark in place of `bilbo: `, shortens a path under the home folder to `~` and wraps the line at the window; a pipe gets the words whole. Each notice keeps its own mark: `●` for `waiting for another bilbo to finish writing the store` and for `rebuilt the catalog from the store`, `▲` for the repair of a torn tail (`cut <n> bytes of a torn frame at byte <n> of <path>`). An error of the system is said in words: `no such file or folder`, `permission denied`, `it is a folder`, `the disk is full`; the words around it, and any path, are as the verb wrote them. A failure bilbo has no words for is said as the system says it, with the first letter of its sentence in lowercase and without `(os error N)`, and nothing else of it changed; an error with no system code keeps its own words. A count in a sentence is grouped by thousands and its noun agrees with it (`1 entry`, `1,412 entries`). Where the store itself answers that it holds no entry, `read`, `forget` and `tag` end the sentence that says nothing was found with `: nothing is kept yet`, `cite` ends the detail of a row that begins `no entry` with it, on standard output, and `recall` says `nothing is kept yet; bilbo remember keeps a file or a note, and bilbo refresh keeps every follow` when its search was withheld because no bilbo has written the store from this state folder. `recall` says `nothing matched` when its search found no hit: an empty store included, and an `--in` scope that names no entry, where nothing is ranked. A page past the end says `nothing on page <n>: the list ended on page <m>`, both for a page past the end of a list that has hits and for `--page 2` of a query with no hits (the list ended on page 1). A store whose `store.lock` is gone has its search withheld even with an index on disk, and says none of these.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | refused, problems found or nothing matched |
| 2 | usage or config error |

`bilbo digest` is the one verb that always exits 0 ([digest](#digest)).

## config

```text
bilbo config [<key>]
bilbo config set <key> <value>
```

Shows every setting: its key, its value and where the value came from. With a key, it prints that key's value alone, for scripts. `bilbo config set <key> <value>` writes one key into the config file and leaves every other byte as it was; the value is one TOML value, and a text that is not TOML is taken as text (`30m`, `anthropic`). A value its key refuses is said in the key's words and nothing is written. When it does not write it says why, prints the key with its whole path and the value, and exits 2; putting that line in the file is yours. It runs even when the file holds a value bilbo refuses, and says so after it wrote: a file with two bad values is mended one key at a time. It takes turns with other writes of the file on the lock beside it. Otherwise edit the config file. [Configuration](configuration.md) lists the keys, their variables and their defaults.

### Output

Standard output, one line per key, in the order [Configuration](configuration.md#keys) lists them:

```text
paths.root = "/home/me/.local/share/bilbo/store" (default)
paths.state = "/home/me/.local/state/bilbo" (default)
paths.cache = "/home/me/.cache/bilbo" (default)
paths.temp = "/tmp" (default)
store.seal_at = "16 MiB" (/home/me/.config/bilbo/config.toml:5)
store.seal_after = "60m" (default)
store.compression = 3 (BILBO_STORE_COMPRESSION)
store.tear_budget = 4 (default)
store.wait = "10s" (default)
follow = [{ path = "/home/me/.claude/projects", kind = "session" }, { path = "/home/me/.codex/sessions", kind = "session" }, { path = "/home/me/.gemini/antigravity-cli/brain", kind = "session" }] (default)
exclude = [] (default)
remember.editor = "" (default)
remember.look.old_after = "24h" (default)
pages.size = "16 MiB" (default)
pages.timeout = "1m" (default)
pages.poll = "5ms" (default)
pages.redirects = 10 (default)
pages.html.depth = 128 (default)
pages.pdf.program = "pdftotext" (default)
pages.pdf.column_gap = 4 (default)
pages.pdf.column_share = 0.3 (default)
pages.look.headings_listed = 10 (default)
pages.look.navigation_lines = 5 (default)
read.budget = 7000 (default)
```

The value is TOML, as the config file would hold it. The origin is `default`, the config file and the line that set the key, the variable, or the flag. On a terminal the values line up and the origins are dimmed.

`bilbo config store.seal_at` prints `16 MiB`: a string without its quotes, any other value as TOML. A key bilbo does not know is a usage error.

A config file or variable that bilbo refuses fails `bilbo config` as it fails every other verb, with the same message, except the 0.20-root refusal and the refusal of a state or cache folder inside the store root, which a verb runs when it opens the store, and `bilbo digest` when it checks the store's folders before that, and `bilbo setup`, though not `bilbo setup --remove`, before it writes anything (`the state folder <path> is inside the store root <root>, which holds only segments; set paths.state to a folder outside the root`). `bilbo config` runs neither. So `bilbo config` checks a file you edited.

### set

`bilbo config set <key> <value>` writes only when the file read again is the old one with that key set. The value is one TOML value; a text that is not TOML is taken as text, and so is a text the key takes only as a text (`bilbo config set llm.anthropic.api.version 2026-10-21` writes `"2026-10-21"`). A byte-order mark and a file's own line end are kept. When it does not write, the file is as it was and no temporary is left in its folder, except that the lock's file, `<config>.lock`, stays there once it was made; it exits 2 with this on standard error:

```text
bilbo: cannot set <key> in <file>: <why>; set it by hand:
```

and the key with its whole path and the value alone on standard output (`derive.enabled = true`): the line is what the file must come to say, and where it goes is yours. `<why>` is one of these:

| Reason | `<why>` |
|---|---|
| The file is a link | `it is a symbolic link` |
| The file is no regular file | `it is not a regular file` |
| The file cannot be written | `it is read-only` |
| The lock's folder or file cannot be made, the lock cannot be taken, the file cannot be read again, the temporary cannot be made, or the rename fails | the system's error |
| The file holds the key as a dotted key | `line <n> sets it with a dotted key` |
| The file makes the key's table with a dotted key | `line <n> sets its table with a dotted key` |
| The file holds the key inside braces | `line <n> sets it inside braces` |
| The file makes the key's table inside braces | `line <n> sets its table inside braces` |
| The file holds the key as a table of its own | `line <n> sets it as a table of its own` |
| The new text does not parse or would change another key | `bilbo could not place it` |

The line number is the first line of what the clause names. A file that did not load before the edit is said as `cannot set <key>: <the error as load says it>; set it by hand:`. After a write that lands, a variable that sets the same key wins over the file and a warning says so, without its value: `<VARIABLE> is set and wins over <key> in <file>`.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | refused, problems found or nothing matched |
| 2 | usage or config error |

## remember

```text
bilbo remember <url> --look [--columns]
bilbo remember <url> [--title <title>] [--columns] [--tag <tag>]...
bilbo remember <file> --origin <origin> --look [--columns]
bilbo remember <file> --origin <origin> [--title <title>] [--columns] [--tag <tag>]...
bilbo remember <capture> --lines <ranges> [--title <title>] [--tag <tag>]...
bilbo remember <file|folder> [--kind <kind>] [--tag <tag>]... [--follow]
bilbo remember - | --edit | (nothing)
```

`bilbo remember --help` shows the forms in two lines and says in each option's row what it goes with.

Keeps files, pages and notes as entries in the store. An entry is a sequence of records, numbered from 1 per generation. Run it again on a file or folder and it keeps only what is new; a note with no file is a new entry each time. It keeps the file or folder it is given; [`bilbo refresh`](#refresh) keeps every follow. A URL, or a saved file with `--origin`, is kept as a page ([A page](#a-page)); `--look` keeps nothing and advises which lines to keep ([A look](#a-look)), and `<capture> --lines <ranges>` keeps those lines ([The lines of a capture](#the-lines-of-a-capture)). A lone `-` keeps a note from standard input, and `--edit` one written in an editor ([A note with no file](#a-note-with-no-file)). With no argument, on a terminal, it asks what to keep ([The prompt](#the-prompt)).

### Kinds

A kind picks the files under the target, splits each into records and proposes the entry's meta. `bilbo remember --help` lists the kinds.

| Kind | Claims | Records |
|---|---|---|
| `markdown` | `.md` files | one per line, newline included; a final line without a newline is one record |
| `session` | files whose name ends in a UUID and `.jsonl` (Claude Code's `<uuid>.jsonl`, Codex's `rollout-<time>-<uuid>.jsonl`), and every `agent-*.jsonl` under Claude Code's `<uuid>/subagents/`, workflow runs' included; each also when packed as `<name>.jsonl.zst`, as Codex packs its older rollouts; and the `.system_generated/logs/transcript_full.jsonl` of an AGY conversation, a folder named by a UUID, as the plain file alone | one per complete line, newline included; a line still being written waits for a later run |
| `conversation` | `.bilbo-conversation.jsonl` files, in the format of [Conversation files](conversation-files.md) | one per complete line, newline included, the header among them; a line still being written waits for a later run |

A `markdown` file that is not UTF-8 is refused. A valid ULID in the frontmatter `id` becomes the entry's id at its first capture; a file with no usable `id` gets a fresh one. A file whose `id` an entry holds under another capture label is that entry when no file at that label still carries the `id`: the entry moves to this file's capture label, the file is kept as any change to it is, and stderr says `moved <path>: its id <id> was held by file:<old path>`. An `id` a forgotten entry holds is another case ([A forgotten file](#a-forgotten-file)). While a file at the old label still carries the `id`, this one is refused: two files with one `id`. So is a file whose own path was already kept as another entry: `refused <path>: its id <id> is held by <label>, but this path was kept as entry <id>`. A renamed note whose `id` another entry than the one kept at that path holds cannot take the name of a note that was deleted, and two such notes cannot swap names: give the file another name, or free the name first with [`bilbo forget`](#forget). A file that keeps its size and its modification time is not read again, so two notes that swapped names are seen only once one of them changes. A file with no usable `id` that moved is a new entry.

A `session` folder walk skips Claude Code's `memory/`, `workflows/` and `tool-results/` folders (a project's memories, a session's workflow definitions and its large tool outputs), but nothing below a `subagents/` folder, where `workflows/wf_*/` holds the subagents of workflow runs. It never claims the `.meta.json` beside a subagent, and never reads it: it names no session. The walk keeps main sessions before the subagents it recognizes from Claude Code's or AGY's layout, so such a subagent's entry names its session's entry as its id label. For Claude Code that is the session `<uuid>.jsonl` in the folder that holds `<uuid>/subagents/`, however deep below it the subagent sits. A subagent first kept before its parent gets the parent's id label when a later run reads the subagent and finds the parent already kept. Growth is one cause of a read, not the only one. A run skips a file only while the catalog keeps a trustworthy stamp for it, and a stamp taken within two seconds of the file's last write is not kept. Which harness wrote a file, Claude Code, Codex, AGY or Cursor (whose Claude-shaped lines carry `role` and no `type`), is read from its lines each time and never stored. A file that is not UTF-8, or whose lines are none of these, is refused.

An AGY conversation is a folder named by a UUID that holds a `.system_generated` folder. A `session` walk that lists such a folder also keeps its `.system_generated/logs/transcript_full.jsonl` when that file is there, and so does one given that conversation's `.system_generated` or `logs` as the target; the rest is walked as in any folder, so whatever a walk kept there before it still keeps. From the conversation's folder down, `.system_generated` and `logs` must be folders and the transcript a regular file, none of them a symbolic link. Of what AGY writes under `.system_generated` the `session` kind keeps nothing else: not `transcript.jsonl`, a packed copy or a chunk, nor a file of `steps/`, `tasks/` or `messages/`. So what a command left running in the background printed is kept only where the transcript holds it. A regular file `<uuid>.json` in a conversation's `.system_generated/subagents/` says that conversation started the one of that name; bilbo reads the name and never the file. The one started is a subagent: its entry names as its id label the entry of the conversation at the top of that chain, which is looked for among the folders beside it, and what the paragraph above says of a subagent first kept on its own holds for it too. A subagent's entry keeps the id label it first got.

A `conversation` file is a chat or an email thread that some other program exported. The entry's id is made from the file's `source`, `id` and `part` alone, so new messages, an edit, another name of the chat or another name of the file keep the entry, and a forgotten one stays forgotten. A path keeps one conversation: a file that now holds another one is refused with `this path was kept as entry <id>, and the file now holds another one: give the new one a file of its own`. The path is free again once that entry is forgotten or has moved with its renamed file. [Conversation files](conversation-files.md#what-bilbo-refuses) lists what else refuses a file.

### Detection

Without `--kind`, every kind says which files it claims under the target. Exactly one kind claims files: it runs. None: there is nothing to keep (exit 1). Several: a usage error that names them and asks for `--kind`. With `--kind`, only that kind runs; an unknown kind is a usage error. `~/.claude/projects` holds `memory/*.md` files, so it needs `--kind session`. A folder of conversation files needs `--kind conversation` once a `.md` file lies in it. A folder under which `session` claims an AGY transcript and `markdown` claims a file needs `--kind` too: a folder of AGY conversations once a `.md` file lies in a visible folder under it, such as a conversation's `scratch/`, or a conversation's `.system_generated` given as the target once a step folder of it holds a `content.md`. While both kinds claim files there, a follow of it with no `kind` fails at each pass, which exits 1 when `refresh` runs the pass itself and 0 when it asks a busy writer for it, with `follow <path>: several kinds claim files under <resolved path>: markdown and session; choose one with --kind`: set `kind` on that follow.

### What the walk skips

A folder is walked recursively. Hidden entries (names starting with `.`) and symbolic links that the walk finds are skipped, and the walk never follows a link, so it cannot loop. A `session` walk reaches behind one hidden name it finds, `.system_generated` in a folder named by a UUID: it looks there for `logs/transcript_full.jsonl`, and for the conversations beside one it kept it lists `subagents/` there ([Kinds](#kinds)). Nothing else under a hidden name it finds is listed or read.

A target named on the command line is taken as given, even when it is a symbolic link or a hidden name, as `find -H` and `git add` treat their arguments. A conversation file whose name starts with a dot is the exception: an exporter is still writing it, so it is never kept. Its capture label is the resolved path, and a kind tests the resolved file, not the name given: a `note.md` link to a file without `.md` keeps nothing.

### Outcomes

An entry is found again by its capture label (`file:<absolute path>`): the path its file was last kept under. For each file:

- **new**: no entry has this capture label yet, and none holds the file's `id`. A file bilbo takes for a forgotten entry's is another case ([A forgotten file](#a-forgotten-file)).
- **appended**: the earlier bytes are unchanged and the file gained records; only those are kept.
- **new generation**: an earlier record changed, the file shrank, or the file is gone from a follow ([A file that is gone](#a-file-that-is-gone)). The older generation stays readable.
- **unchanged**: nothing to keep. A file that was only renamed is unchanged too: the run writes its move alone, so `stored bytes` is over 0. A file whose size and modification time are those of its last capture is not even read, while the catalog holds that capture's stamp; a file written within two seconds before a run looked at it is read again by the next run. While a field rule of [`exclude`](#what-exclude-leaves-out) is set, every `markdown` file is read to be judged, an unchanged one too. A file a run passes over for a forgotten entry is unchanged too ([A forgotten file](#a-forgotten-file)).
- **excluded**: a rule of `exclude` names the file. Nothing of it is kept and it counts in none of the totals ([What exclude leaves out](#what-exclude-leaves-out)).
- **refused**: the file is named on stderr with its reason, and the run goes on.

### A file that is gone

Nothing is ever taken out of the store: an entry outlives its file, and `bilbo read` reads it. What a gone file does to `recall` depends on the kind, and only a pass over the follows looks: [`bilbo refresh`](#refresh), or the pass another bilbo runs for it.

- A `session` file that is gone changes nothing. Harnesses delete old sessions, and keeping them is what bilbo is for: the entry stays as it was, in `recall` too.
- A `conversation` file that is gone changes nothing either, so an exporter can keep the recent months alone. [`bilbo forget`](#forget) takes a conversation out of `recall`.
- A `markdown` file that is gone from a followed folder withdraws its entry: the entry gets a new generation with no record, so `recall` no longer gives that entry once the run has brought the index up to date. stderr says `withdrew <path>: its file is gone; bilbo read <id>#g<n> prints the outline of what it held`, and the entry counts in `new generation`. `bilbo read <id>#g<n>:r<a>-<b>` prints its records. When the file is back with text, the next run keeps it into the same entry, as `appended`. For an entry forgotten since, see [A forgotten file](#a-forgotten-file).

The pass keeps every follow's files first and looks for gone files after, so a note that was renamed or moved to another followed folder is moved, not withdrawn. A note whose file was refused in that pass because its new name was kept as another entry is not withdrawn either: its file is not gone. A follow withdraws only when it kept or found unchanged at least one of its files in that pass: a follow whose folder is missing, or shows no file, or whose files all vanished, withdraws nothing. A file that [`exclude`](#what-exclude-leaves-out) leaves out counts as shown, since it is there. So a folder that was emptied, or a disk that is not mounted, takes no note out of `recall`, and the last note a follow shows stays in `recall` when it is deleted, unless a follow above it still shows a file. Such a pass says how many of these notes `recall` still gives, on a line of its own: `recall still gives <n> entries whose file is gone from <path>; a follow that keeps no file withdraws nothing`. The `<path>` is the resolved one, so a follow whose path goes through a link that leads nowhere gets no such line. Once the follow keeps one file again, the pass withdraws the others that are gone, and [`bilbo forget`](#forget) takes a single note out of `recall`. Only a path the system says is not there is gone: one that cannot be looked at is left as it is. A follow of one file never withdraws.

Each follow decides alone, for every entry kept under its folder: a follow above another one withdraws under it too. A subfolder that is a mount point and is not mounted looks like an empty folder, so the notes under it leave `recall` until it is back. A note is gone under its old path too when a file still answers there under another: on a volume that folds case, after its name or a folder above it changed only in case; or after a rename to a name its kind does not claim (`n.md` to `n.MD`). One limit: when the followed folder itself is renamed only in case, that follow no longer names the entries kept under its old spelling, as after any moved folder: a note with an `id` moves, and a note with none is kept again and stays twice, unless a follow above the folder still shows a file and withdraws the older entry.

A run with a target withdraws nothing, and `bilbo remember <a file that is gone>` is an error.

### What exclude leaves out

A `[[exclude]]` table of the config names what bilbo never keeps and `bilbo derive` never sends: a path, or a field of a Markdown file's frontmatter and its values ([`exclude`](configuration.md#keys)).

```toml
[[exclude]]
path = "/home/me/vault/private"

[[exclude]]
field = "sensitivity"
values = ["restricted"]
```

A path rule names a file, or a folder with all under it, by whole components: `/home/me/vault/private` covers `private/walnut.md` and not `private-old/walnut.md`. It is compared with the resolved path of a file, so a rule spelt through a symbolic link covers what the link points at. A rule that names a session's file covers its subagents' files too. A path that is not there is said on each pass, `exclude names <path>: no such file or folder`, and the rule still covers it once it appears. A rule whose path is a follow's path, or a folder above it, is a contradiction: the pass stops before it keeps, forgets or withdraws anything, exits 1 and names the rule and the follow, so that you take one of the two out of the config. Where the config file declares no `follow`, the follow is a default one and the line says so instead: `exclude names the path <rule>, which is or holds the default follow <follow>: declare your follows with a [[follow]] list in the config, which replaces the default ones`.

A field rule reads the frontmatter of a Markdown file, between `---` lines, as YAML, and reads in the same way a saved file kept as a page, in any format but PDF. Only fields at the top level are asked, and every value under such a field counts, so a list or a nested value does. A name and a value are compared whole, as text, without regard to case or to the white space around them: `yes` is not `true`, `"[[restricted]]"` is not `restricted`, and `a, b` is one value. Sessions and conversations have no fields, so only a path rule reaches them.

A frontmatter bilbo cannot read is one that is not valid YAML, is not closed, stands between `+++` lines, holds an alias, a merge key or more than one document, or is not one set of fields. A quoted value or a list in brackets that runs on to a later line has to be indented there, its closing quote or bracket too: one of those in the first column leaves the frontmatter not valid YAML. A file whose first line starts with `{` is taken for JSON frontmatter, which bilbo does not read either: it ends at the first line that is `}` alone, and is the whole file when there is none. A Markdown file that is not UTF-8 is refused as it always is, `not UTF-8 (byte <n>)`, and is neither judged nor kept; a page that is not UTF-8 counts as a frontmatter bilbo cannot read. When such a text holds the name of a ruled field before a `:` or a `=`, the file is refused: `refused <path>: exclude cannot be judged: <reason>`. An entry kept of it before stays, the line ends `; to take the kept entry out now, run bilbo forget <id>`, and `bilbo derive` sends nothing of it. Without such a name the file is kept as any other. A frontmatter that is not closed is judged by the whole document, so a file that opens with a `---` line across the page and says `sensitivity:` further down is refused too.

A file that a rule names is not kept, by a pass or by hand, and stderr says `excluded <path>: <why>`, or `excluded <n> files: <why>` for more than one file of one rule, on every run that meets it. A run by hand that left out everything it claimed says `nothing to keep: exclude leaves out <file>`, or `... every file under <folder>`, and exits 1. `--follow` does not save a target that a rule names, itself or by a folder above it, since that follow would stop every later pass: it says `not saved as a follow: exclude names the path <rule>, which is or holds <target>`. `bilbo setup` saves no such follow either, and says the same reason. Where either of them writes the default follows, it leaves out one that a rule names.

Every pass over the follows, which is [`bilbo refresh`](#refresh) or the pass another bilbo runs for it, first forgets each entry kept from a file that a rule now names, as [`bilbo forget`](#forget) does, with what belongs to it. It judges an entry by the path in its capture label, then by its file as it is now, and by the text it kept last when the file is gone or cannot be judged. A doubt alone forgets nothing. An entry whose `id` a followed file that no rule names holds, and the file at its old path does not, is not forgotten: the note was renamed, so the pass moves the entry to it, also when a rule names what stands at the old path now. When the pass refuses that file, the entry stays as it was. So does an entry whose old path cannot be looked at, when such a file holds its `id`. stderr says `forgot <path>: <why>; once no rule names it, bilbo remember <path> keeps it again` for each, or, for a file that is gone, `forgot <path>: <why>; bilbo read <id>#g<n> prints the outline of what it held`. A wide rule inside a follow forgets all it names, and an entry whose file is gone cannot come back. A run with a target forgets nothing.

Taking a rule out brings back nothing by itself. A pass then passes over each forgotten file, as it does after `bilbo forget` ([A forgotten file](#a-forgotten-file)), and `bilbo remember <path>` keeps that one again. A folder as the target passes forgotten files over too, so each file has to be named. A file that was never kept is kept by the next pass.

While a rule is set, [`bilbo derive`](#derive) asks the rules of each entry kept from a file before it sends anything of it: by its path, by its file as it is now and by the text it kept. It sends nothing of one that any of the three names or cannot judge, also before a pass has forgotten it. Under any rule it also sends nothing of a Markdown entry or a conversation whose kept text gives an `id` that the file at its path does not: that file is another document's, and the entry's own may have moved under a rule. It sends nothing of a Markdown entry whose file is not there or cannot be read either, since that file may have moved under a rule; `bilbo derive <id>` then says `<id> is not sent: exclude cannot be asked, since its file is gone or cannot be read`. A rule does not stop the retirement of the summary of an entry with no record left, which sends nothing ([Summaries](#summaries)).

What a rule does not reach:

- Old text stays in the store: `bilbo read <id>#g<n>` still prints it, and a copy or a backup of the store holds it.
- A session in which an agent opened or printed a private file is kept, searched and can be sent. A rule judges files, never what a transcript quotes.
- What `bilbo derive` sent before the rule was written was sent. A file restricted while a run of `derive` is under way can still be sent if the run had planned it; the answer is then dropped.
- A note typed with `bilbo remember -` or `--edit` and a page fetched from a URL name no file, and no rule is asked about them. A page kept with `--origin` from a file before the rule stays, and so do the lines kept from a look made before it.
- A note moved into an excluded folder, or moved and marked at once, is not forgotten. Its old entry is withdrawn as for any gone note ([A file that is gone](#a-file-that-is-gone)), so its text leaves `recall`, unless its follow shows no file any more. The notes `derive` wrote of it stay until `bilbo forget <id>`. The same holds for a note with no `id` that was moved and edited at once. Another file that has taken the old path changes this. When a rule names that file, the entry is forgotten, unless a followed file that no rule names holds the note by its `id`; so a note the pass cannot find, one moved out of the followed folders or one it cannot read, is forgotten too. When no rule names that file, the entry goes on with that file's text, and the note's own text is left in earlier generations alone, or the entry stays as it was when the file is refused.
- A note that was renamed, marked and given a frontmatter bilbo cannot read between two passes is neither forgotten nor kept again: its entry keeps the old text in `recall`, and `bilbo derive` sends nothing of it. `bilbo forget <id>` takes it out.
- The pass follows a renamed note by the `id` in the text its entry kept last. An entry that an earlier pass gave another file's text is forgotten when a rule names that file, though the note itself is clean; `bilbo remember <path>` keeps it again.
- Two notes that swap names between two passes, one of them marked: the pass leaves out the marked one and keeps nothing of the other, which it refuses (`... but this path was kept as entry <id>`) or, when its size and time are those of the file it replaced, passes over as unchanged. The marked note's entry keeps its old text in `recall`. `bilbo forget <id>` takes it out.
- A note moved out of a folder before the first pass under a path rule of that folder is moved and kept, when a followed folder shows it and its frontmatter has an `id`: no rule names it where it is now.
- A session or a conversation file moved into an excluded folder keeps its old entry, since such a file that is gone changes nothing, and `bilbo derive` can still send it.
- A rule that names the file of an AGY subagent keeps the ones it started out from then on. One kept before stays, and `bilbo derive` can still send it, until a rule names it or the top conversation.
- A subagent's transcript kept by hand before its session was kept is judged by its own path, so a rule that names the session's file alone does not take it out: `recall` still gives it and `bilbo derive` can send it. Name the transcript in a rule of its own, or run `bilbo forget <id>`.
- The files that `derive.instructions`, `derive.tags.instruction` and `derive.summary.instruction` name are sent as you configured them, and no rule is asked about them.
- A kept entry is judged by the path in its capture label. A rule that names a packed session file keeps it and its new subagents out from then on, and the entry kept from it stays until a rule names the path without `.zst`.
- A nested field, an inline `field:: value` and a tag in the text are not read. No Unicode normalisation is made. Of a block between `+++` lines only a name right before a `=` or a `:` is seen, so a table or a dotted key that starts with it is not.
- A hard link to an excluded file, from outside the folder, is another path and is kept.
- A run reads the rules when it starts, so a pass another bilbo asked it for, and the end of a long run of `derive`, go by the rules it started with.
- When a pass fails after it forgot entries, the lines that say so are lost.

### A note with no file

```text
bilbo remember - [--tag <tag>]...
bilbo remember --edit [--tag <tag>]...
```

`bilbo remember -` keeps what it reads from standard input, to its end, as a note: an entry of the kind `note`, which [`recall`](#notes) lists apart from the chunks. Each call is a new entry: the same text piped twice is two notes. The text is kept as UTF-8, without the white space at its start and its end; a text with nothing left keeps nothing and exits 1. A note the store would keep only as a placeholder is refused: one that is nothing but encoded data, as the store judges it for any record (a long run of base64 characters, alone or after a `data:` head; a run of hex digits alone is kept). `--tag` works as for a file; `--kind` and `--follow` do not stand with a note. The `-` is taken as typed: a file named `-` is given as `./-`.

A run that keeps a note prints the two lines of Output with `new 1`, and `kept the note as <id>` on stderr. `bilbo read <id>` prints the note; its capture label is `note:<id>`, until it is forgotten. The run brings the search index up to date as any `remember` does, so `recall` finds the note at once. `bilbo derive` writes no note about it. Where `derive.in` names it, a run may send its text to the provider for its summary, by the rules of [Summaries](#summaries): a note of fewer than `derive.summary.least` tokens gets no first one. `derive.not_in`, or `derive.summary.enabled = false`, keeps a note from any.

`bilbo remember --edit` opens an editor on an empty file and keeps what was saved, as `git commit` does for a message. The editor is the command of [`remember.editor`](configuration.md#keys), which `bilbo config remember.editor` prints. `/bin/sh` runs it with the file as its last argument; with no editor, the run exits 2. The file is `note.md` in a folder bilbo makes for it, yours and of mode 0700, `.bilbo-note-<id>` in the folder of [`paths.temp`](configuration.md#keys), which `bilbo config paths.temp` prints. The mode is what keeps others out: bilbo does not look at an access list a temp folder hands down to what is made in it. A file that is empty or holds only white space keeps nothing and exits 1. An editor that exits with another code than 0, or that a signal ends, keeps nothing, whatever was saved. An editor that ran and whose end bilbo could not learn keeps nothing either, and its file stays where the line says. The folder is removed, with all it holds, when the note was kept or there was no text. When there was text and the note was not kept, it stays and the run's line says where the file is, so what you wrote is not lost; it is yours to remove. When the store failed at the write of the note itself, the line also gives the id the note may be under; a store that failed before that wrote nothing, and its line gives no id. An editor that failed is said first, whatever its file holds. The store is opened only after the editor is done, so no other bilbo waits while you write.

A note kept this way cannot be changed: [`bilbo forget <id>`](#forget) takes it out of `recall`. A note you will want to edit is a Markdown file in a followed folder, which `remember` and `refresh` keep up with.

### A page

A page is the text of a web page, a saved file or a PDF, kept as one entry of the kind `markdown` that bilbo itself got, converted and kept word for word. It is named in one of three ways:

- `bilbo remember <url>`: bilbo fetches it. A target is a URL when its first bytes are exactly `http://` or `https://`; `HTTP://x` and `ftp://x` are paths, and a file under a folder named `http:` is given as `./http:/...`.
- `bilbo remember <file> --origin <url>`: a saved file, with the URL it came from. bilbo sends no request.
- `bilbo remember <file> --origin doc:<name>`: a saved file that has no URL, under a name of one line with no `"` and no `\`.

A saved file that [`exclude`](#what-exclude-leaves-out) names, or that it cannot judge, is refused, for a keep and for a look: `refused <origin>: <why>`. Its frontmatter is judged whatever its format is, a PDF apart.

The origin is the text as typed: `https://example.org/garden/beds` and `https://example.org/garden/beds/` are two origins, and a redirect never changes it. The entry's capture label is `url:<url>` or `doc:<name>`, so the same origin kept again is the same entry ([The same page again](#the-same-page-again)). Both forms are formats: stores hold them, and `bilbo read` and `bilbo tag` print them. Neither is a path, so no follow withdraws such an entry and no session id names it.

A run keeps the whole page. To keep part of it, look first ([A look](#a-look)).

**What a command line may say.** A command line has one outcome, and a usage error (exit 2) is told before any request, any read of a file, any program and the store. Once the parser's own errors and the form are past, a target in bilbo's own `.looks` folder is a held file. Named with `--lines` it is the third form, which keeps those lines when the capture passes ([The lines of a capture](#the-lines-of-a-capture)); it takes `--title` and `--tag`, and any other option, or a `--lines` that is no ranges, is a usage error (exit 2). Named without `--lines`, with any other option (`--origin`, `--look`, `--kind`, `--tag`) or with none, the capture is judged first, which reads its two files and can remove an old pair, and the run ends with a line of the capture's table and exit 1, never with a usage error. The folder itself is no capture: `<folder> is no capture of a look: --lines takes the path a look printed`, exit 1. The first thing that fails is the one error said, in this order: the parser's own errors; the form; what stands together; each value.

- A page option alone never opens the prompt: `--origin`, `--look`, `--lines`, `--title` or `--columns` with no target is `<option> needs a target`.
- A note takes no page option: `<option> does not stand with a note: a note is no page`.
- `--lines` takes the capture a look printed and nothing else: with a URL it is `--lines keeps lines of a capture a look printed, not of a URL: look first, then name the path the look prints`, and with `--kind`, `--follow`, `--origin`, `--look` or `--columns` it is `<option> does not stand with --lines: --lines takes the capture a look printed, alone, which holds what the look read`.
- A URL is its own origin: `--origin does not stand with a URL: the URL is the origin`.
- A page is always kept as `markdown`, and is no follow: `--kind does not stand with a page: a page is kept as markdown` and `--follow does not stand with a page: a follow is a file or folder`.
- A look keeps nothing: `--title` and `--tag` give `<option> does not stand with --look: a look keeps nothing`.
- A file or folder with no `--origin` takes none of `--look`, `--title` and `--columns`: `<option> needs a URL, or a file with --origin`.

A value is refused, each with its own sentence:

| Value | Refused when | Error |
|---|---|---|
| a URL, or a URL given to `--origin` | nothing stands between `://` and the first `/`, `?` or `#`, or what stands after a bracketed host's `]` is neither empty nor a port | `the URL '<url>' names no host` |
| | an `@` stands there | `the URL '<url>' holds a user name or a password: give it without them` |
| | what follows a host's `:` is not 1 to 5 digits making a number from 1 to 65535 | `the URL '<url>' names a port that is not a number from 1 to 65535` |
| | it holds a `#` | `the URL '<url>' holds the fragment '#<fragment>': give the page's URL without it` |
| | it holds white space, a control character, `"` or `\` | `the URL '<url>' holds white space, a control character, '"' or '\'` |
| `--origin` | it begins with none of `http://`, `https://` and `doc:` | `--origin '<value>' is neither an http or https URL nor doc:<name>` |
| | it begins `doc:` and what follows is blank, or holds a line feed, a control character, `"` or `\` | `--origin 'doc:<name>' needs a name of one line with no '"' and no '\'` |
| `--title` | it is blank, or holds a line feed or another control character | `--title must be one line that is not blank, with no control character` |

**What bilbo takes.** The bytes are told once, by these rules in order, and the first that holds decides.

| From | Rule | Read as |
|---|---|---|
| a URL | the answer's media type, in lower case and without its parameters: `text/html` or `application/xhtml+xml` | `html` |
| | `application/pdf` | `pdf` |
| | any other `text/*` | `text` |
| | no media type, or `application/octet-stream`: the bytes begin `%PDF-` | `pdf` |
| | the same: after a byte order mark and white space the bytes begin `<!doctype html` or `<html`, in any case | `html` |
| | the same: anything else | `text` |
| | any other media type | refused |
| a saved file | the bytes begin `%PDF-` | `pdf` |
| | the name ends `.html`, `.htm` or `.xhtml`, in any case | `html` |
| | the name ends `.md`, `.markdown` or `.txt`, in any case | `text` |
| | any other name: the bytes begin as HTML does above | `html` |
| | anything else | `text` |

- **`html`** must be UTF-8 after one byte order mark. It is converted to Markdown by the rules `bilbo` 0.20's library used, except that a page is refused when its Markdown would pass `pages.size`, which is judged before the table that would pass it is laid out, and when its elements nest deeper than `pages.html.depth` (`html` counts as 1), and that a code block's language that holds a backtick is left out, so the fence bilbo writes is one it reads back as a fence. The nesting is judged after the page is parsed, over every element of it, the six elements the converter drops among them, before anything is rendered. A conversion that leaves only white space is refused.
- **`text`**, Markdown and plain text alike, must be UTF-8 after one byte order mark. It is kept as it comes, with each CRLF and CR turned into LF and a final line feed added where there is none. Only white space is refused.
- **`pdf`** is read by the program `pages.pdf.program` names, which the machine must have: bilbo brings none. bilbo starts it twice, with `-v` for its version and then for the text, with `-layout -enc UTF-8 -eol unix -nopgbrk - -` and the PDF on standard input. `--columns` leaves `-layout` out, which is the program's own reading order. The text is then treated as `text`; a PDF with no text, a scan, is refused. Nothing the program prints on standard error is shown. A PDF's extractor is recorded in the entry ([A page's text](#a-pages-text)).
- Anything else is refused, and nothing is kept or held.

A saved file is read from the opened regular file, at most `pages.size` and one byte more: a file of exactly that size is taken and one a byte over is refused before any conversion or program. A target that is no regular file is `cannot read <path>: <reason>`.

**The fetch** is a `GET` of the URL, and of each URL a redirect leads to. It sends `accept`, `accept-encoding: identity` and `user-agent: bilbo/<version>` and no other header but `host`. It reads at most `pages.size` and one byte of body, and it ends after `pages.timeout` whatever it is doing: the one wait spans the lookup, the connection, every redirect and the body. `https` is verified against the system's certificates; plain `http` is fetched too. The proxy is decided once, for the URL as typed: none when its host is a literal loopback address, else the one the HTTP crate reads from the environment. bilbo asks through an http or https proxy alone. Where the environment names a proxy of another kind, a SOCKS one among them, and its bypass list does not exempt the host about to be asked, nothing is asked and the fetch ends with a line of its own.

bilbo follows a redirect itself, one ask at a time, at most `pages.redirects` times. An answer of the 300s that names a `Location` is a redirect: its body is never read, its `Location` is resolved against the URL that gave it as RFC 3986 section 5.2 says, the fragment is dropped, and the URL it leads to is judged as a typed one is (the scheme in any case, a host, no user name or password, a port that is a number from 1 to 65535, no white space, control character, `"` or `\`) before anything is asked of it. A page kept under an origin is therefore what that origin's own chain of redirects gives, and a redirect to a URL that fails that judgement ends the fetch with a reason of its own, which never shows the target, since it can hold a password. With `pages.redirects` at 0 no `Location` is read, and a redirect's answer is the answer. Every field of an answer's head counts: each `content-encoding` field, comma lists included, and each `content-type` field, read from its bytes before the first `;`.

When a redirect was followed, stderr says `redirected <url>: the answer came from <final url>`; the origin and the label stay the URL as typed.

**What fails the fetch,** the first row that holds. `<url>` is the URL as typed, and every value from outside in a line (a path, a heading, a media type, a coding, the final URL, a system's or a connection's words) is written escaped, so none ends a line or starts another.

| When | Line |
|---|---|
| the HTTP crate cannot read the URL | `cannot fetch <url>: it is not a URL bilbo can fetch` |
| the environment names a proxy that is neither `http` nor `https`, and its bypass list does not exempt the host | `cannot fetch <url>: the environment names a proxy that is neither http nor https, and bilbo uses no other` |
| a lookup gave no address | `cannot fetch <url>: the host was not found` |
| at a hop whose URL is `https`, the handshake failed | `cannot fetch <url>: the secure connection failed: <the error's words>` |
| any other error of the system before an answer | `cannot fetch <url>: the connection failed: <the system's words>`, or `the connection failed` when the crate gives no error of the system |
| a redirect is answered when `pages.redirects` were already followed: its `Location` is not read | `cannot fetch <url>: it needed more than <n> redirects` |
| a redirect names a `Location` that is no text, or more than one | `cannot fetch <url>: it answered <status> with a Location bilbo cannot read` |
| its target is neither `http` nor `https`, names no host, holds a user name or a password, has a port that is no port, holds white space, a control character, `"` or `\`, or the crate cannot read it as a URL | `cannot fetch <url>: it redirects to a URL that is neither http nor https`, `... that names no host`, `... that holds a user name or a password`, `... whose port is not a number from 1 to 65535`, `... that holds white space, a control character, '"' or '\'`, `... bilbo cannot fetch` |
| `pages.timeout` ran out | `cannot fetch <url>: it did not answer within <pages.timeout>` |
| the status is not 200 to 299 (a 300s status with no `Location`, or with `pages.redirects` at 0, is said so) | `cannot fetch <url>: it answered <status>` |
| a `content-encoding` that is not `identity`, in any case | `refused <url>: it answered with the content coding <coding>, which bilbo does not undo` |
| a `content-encoding` field that is no text | `refused <url>: it answered a content coding bilbo cannot read` |
| a media type bilbo does not take | `refused <url>: it answered <media type>; bilbo takes HTML, Markdown, plain text and PDF` |
| a media type that is no text, or two `content-type` fields of different types | `refused <url>: it answered a media type bilbo cannot read` |
| more than `pages.size` bytes came, also when the body then broke off | `refused <url>: it is over pages.size (<size>)` |
| the body broke off | `cannot fetch <url>: the answer broke off: <the system's words>` |
| anything else the crate reports | `cannot fetch <url>: the request failed` |

A failure is told by the hop it happened at: a handshake that fails at an `https` hop is the secure connection's, also when the typed URL was `http`. A failure after a redirect says its line for the URL as typed. A `cannot` line exits 1 and keeps and holds nothing; a `refused` line is a refusal of the run and exits 1: a keep prints the two lines with `refused 1` on standard output, and a look prints nothing there.

**The PDF program** never ends a keep by its version run: a version is read only from a first line of standard error that begins `pdftotext version ` and goes on with 1 to 32 characters, each a letter, a digit, `.`, `-`, `+` or `_`, up to white space; anything else gives no version. The text run's end is judged in this order, each after `cannot read <origin>: it is a PDF and `:

| When | Line |
|---|---|
| it could not be started | `<name> could not be started: <the system's words>; pages.pdf.program names the program` |
| the system failed while its output was read or its end waited for | `<name> could not be run to its end: <the system's words>` |
| either stream passed `pages.size` | `<name> printed more than pages.size (<size>)` |
| `pages.timeout` ran out | `<name> did not finish within <pages.timeout>` |
| a signal ended it | `<name> was ended by a signal` |
| it exited with another code than 0 | `<name> exited with code <n>` |

`<name>` is what follows the last `/` of `pages.pdf.program`. On every end the program's process group is stopped. `--columns` on bytes that are no PDF changes nothing and is said: `--columns changed nothing: <origin> is not a PDF`.

**What bilbo refuses to keep,** `refused <origin>: <reason>`. A keep prints the two count lines with `refused 1` on standard output, and a look prints nothing there:

| Reason | When |
|---|---|
| `it is over pages.size (<size>)` | a body, a saved file, or a text that passes the size by the final line feed it lacks |
| `its Markdown would be over pages.size (<size>)` | the converter's bound |
| `its elements nest deeper than pages.html.depth (<n>)` | the nesting bound |
| `not UTF-8 (byte <n>)` | the bytes are not UTF-8, counted from the first byte as it came |
| `it converted to no text`, `it holds only white space`, `<name> found no text in it` | `html`, `text`, `pdf` |
| `the kept lines hold no text` | the lines chosen hold nothing but white space |
| `its entry would carry more than tag.cap tags (<n>)` | `--tag` would pass the cap |
| `the store would keep only a placeholder for line <n> of its text, which it takes for encoded data` | the opaque rule ([Opaque strings](#opaque-strings)) |

A file with no kind to claim it is `nothing to keep`: without `--origin`, a saved page is no markdown file, and stderr adds `a saved page needs its origin: --origin <url> or --origin doc:<name>` after `nothing to keep: no kind claims a file under <path>`, when the target is one regular file.

### A look

`--look` fetches or reads, converts and keeps nothing: it opens no store and takes no lock of it. It checks the folders as the store does first, so a state folder inside the store's root is the config error it is for every verb. It holds the converted text and prints four facts on standard output:

```text
capture: /home/me/.local/state/bilbo/.looks/<o>-<d>.capture
read as: html
title: Raised beds
lines: 15-388 of 412
```

- `capture:` is the held text, whole, a line of the page a line of the file, so a line's number there is its number for `--lines`. The path is printed as it is and never escaped; to a person it is shortened at the home folder.
- `read as:` is `html`, `text` or `pdf`.
- `title:` is the text of the heading a keep would take its title from, or `-`.
- `lines:` is the lines a keep is advised to take, then `of` and the capture's count of lines, never grouped by thousands: they are copied into `--lines`. With no title and no content it runs from the first line that is not blank to the last; where the start would fall past the end, it is the whole, `1-412 of 412`.

**The advice** is the converter's. The content is the page's only `<main>`; with no `<main>` at all, its only `<article>`; two `<main>` elements give none, whatever the articles. The advised lines end at the last line that is not blank, of the content when there is one, else of the capture. They start at the line after the title's when there is no content or the title's line stands inside it; else at the content's first line; else at the capture's first line that is not blank. The title's line is the first level-1 heading in the content, else in the capture; a heading whose line holds a control character is passed over.

**Warnings** go on standard error, `▲` to a person, and a look that raises them still exits 0:

| Line | Raised by |
|---|---|
| `unclosed fence: the code fence on line <n> is never closed` | a fence with no closing fence |
| `navigation suspect: lines <a>-<b>, <n> lines of links only` | each run of `pages.look.navigation_lines` lines or more, outside fences, that hold nothing but links or images |
| `heading lost: <h<level>> '<text>' is not a heading in the capture` | `html`: a page heading with no heading line of the same letters and digits in the capture; the first `pages.look.headings_listed` of them |
| `heading lost: <k> more` | the rest of them |
| `columns suspect: a gap of <g> spaces or more inside <n> of <m> lines; --columns reads a PDF column after column` | `pdf` without `--columns`: at least the share `pages.pdf.column_share` of the lines with text hold an inner gap of `pages.pdf.column_gap` spaces |

The first four are the converter's own. The columns advice's two defaults were read off three PDFs, which is a small sample; the converter's five gaps stand as they were in 0.20: it demotes a sixth-level heading to seven marks, writes MathML twice, flattens nested lists, drops struck text and drops links in headings.

**What is held,** in `<state>/.looks/`, a hidden folder of mode 0700 that bilbo makes, so no follow claims a file there and none ends in `.md`:

- `<o>-<d>.capture`, the capture; `<o>` is the first 32 hex digits of the SHA-256 of the origin's label and `<d>` the first 32 of the capture's own SHA-256. The name says the origin and the text, so a path names one text.
- `<o>-<d>.look`, the capture's record of nine lines (`look: 1`, `label`, `digest`, `looked`, `external`, `file`, `read`, `extractor`, `title`), published after the capture. A look that gives the same text of the same origin prints the same path and replaces the record; a look that gives other text holds a second pair, and the first stays keepable until it is kept or old.
- `.lock`, which every reading, publishing and removing of a held file is done under. Nothing else is done while it is held: no request, no program, no store.

Each file is of mode 0600 and is opened as the state folder's private files are: a link, a second name, another user's file or another mode is refused. A look whose path cannot be printed as it is, or whose record would be over `pages.size`, holds nothing: `cannot hold the look in <folder>: <reason>` (`■`, exit 1).

**For how long.** A look is old when `remember.look.old_after` or more has passed since its bytes were got, the limit itself included; a look from the future is too old. Every run with a URL, a saved file or a capture sweeps the folder after its own outcome is decided: each record that is old goes with its capture, and so does each capture with no record, and each unfinished name, when its file was last written that long ago. The pair the run just published and the pair a run with a capture named is working on are never swept. The sweep never changes the run's answer, and takes only a name the look's grammar gives whose file passes the same judgement a record's read uses; it leaves what it cannot open. A pair goes record first, and its capture only once the record is gone.

`.looks` is bilbo's own folder, and it is held to that judgement and to this rule, and to no more: a name that answers under another case on a volume that folds case, a race a person runs against their own run inside the folder, and a file this user cannot open are not planned for.

### The lines of a capture

`bilbo remember <capture> --lines <ranges>` keeps those lines of the capture a look printed, as `2-70,83-87`. A range is a line number or two joined by a hyphen, with no sign, no space and no leading zero, of at most nine digits; ranges ascend and each starts after the one before it ends, and ranges that touch are one. It sends no request and starts no program: the origin, the day, whether the bytes were external and the PDF's line come from the capture's record. `--title` and `--tag` stand with it; nothing else of a page does.

The command names the capture and nothing else of its source, so the text the lines are cut from is the one the look printed, also after a second look of the same origin. It is judged in this order, and each line says what to do next. None falls back to another capture of the same origin:

| What the run finds | Line | Removed |
|---|---|---|
| the path's last part is no `<o>-<d>.capture`, or its folder is not this run's `.looks` | `<path> is no capture of a look: --lines takes the path a look printed` | nothing |
| `.lock`, the capture or its record is the config file | `<that path> is the config file` | nothing |
| neither the capture nor its record is there | `no look holds <path>: its lines were kept already, or its look is older than remember.look.old_after (<value>); look again and choose the lines again` | nothing |
| `.lock`, the capture or its record is a link, has a second name, is another user's or is not of mode 0600 | the words for such a file, then `; look again` | nothing |
| the capture is there and its record is not | `no record holds <path>: its look did not finish; look again, and when the look prints this path the lines stand` | nothing |
| the record is no record of a look, or is over `pages.size` | `<record's path> is no record of a look; look again` | nothing |
| the look is old | `the look of <origin> is older than remember.look.old_after (<value>)<again>` | the pair |
| the record is there and its capture is not | `the capture <path> is gone<again>` | the record |
| the capture is over `pages.size`: the key was made smaller since the look | `the capture <path> is over pages.size (<size>)` | nothing |
| the capture's SHA-256 is not the record's | `the text at <path> is not the text the look wrote<again>` | the pair |
| the record's `title` names a line that is no level-1 heading the look could take | `<record's path> is no record of a look; look again` | nothing |
| `--lines` ends past the last line | `--lines goes to line <b>: the capture holds <n> lines` | nothing |

`<again>` is `; bilbo remember <url> --look looks again`, or `; bilbo remember <file> --origin <origin> --look looks again`, each with `--columns` after `--look` where the look read a PDF column after column, or `; look again` where the look's saved file is not known or a value would not show as written. An error of the system on one of these files is `cannot read the look in <folder>: <the system's words>` and removes nothing.

**What a keep removes.** A keep that ends kept removes the pair, record first, when the record is still, byte for byte, the one the keep judged. A record of other bytes was written by a later look of the same text or the same origin, and it stays with its capture, since that look is not the keep's. A pair that could not be removed is said, `could not remove <path>: <the system's words>` (`▲`), and the keep's lines and exit code stay. A keep that is refused, or that fails before or at the store, leaves the pair, so the lines can be chosen again. A keep that ended kept removes it also when the close then refuses or fails.

**A capture named without `--lines`** is never kept as a file, and no follow claims it: after the table above passes it is refused, `<path> is a capture a look holds: --lines <ranges> keeps its lines, and --lines 1-<n> keeps it whole`, or, when `--origin` or `--look` was given, `<path> is a capture a look holds, and its origin was given at the look: leave <option> out and give --lines`. That holds for a path typed at the prompt of a bare `remember` too. It exits 1, keeps nothing and leaves the pair.

### A page's text

A page's entry is one text: a frontmatter, then the body.

```markdown
---
id: 01JC5Q3V7XKM4P8R2T6W9YB0DE
fetched: 2026-12-03
origin: "url: https://example.org/garden/beds"
digest: sha256:<64 hex digits>
kept: 15-70,83-388
capture: external
extractor: pdftotext 26.11.0 -layout
---
# Raised beds

<the kept lines, each ending in a line feed>
```

- `fetched` is the UTC day of the instant bilbo got the bytes: the file's read, the answer's arrival, or the look's for a capture kept later. A PDF read before midnight and converted after it is of the earlier day.
- `origin` is `"url: <url>"` or `"doc: <name>"`.
- `digest` is `sha256:` and the SHA-256, in lower-case hex, of the body: every byte after the line that closes the frontmatter.
- `kept` is left out exactly when the lines kept are the whole capture. Otherwise it lists the lines the body holds, each range as `<a>-<b>`, one line as `7-7`.
- `capture: external` is there only when bilbo did not fetch the bytes: a saved file.
- `extractor` is there only for a PDF: the program's name, then the version when the version run gave one, then ` -layout` when that argument was given.
- The body is `# <title>`, an empty line, then the kept lines. The title is `--title`, as typed; else the text of the heading on the title's line; else the origin, and the run warns `no level-1 heading gives a title: the title is the origin; --title gives one`. When the title came from the title's line and that line is among the kept lines, it stands as the title line and is not kept twice.
- When a kept line outside the fences of the kept lines begins `# `, every heading line outside those fences gets one mark more, and the run warns `the kept lines hold a level-1 heading, so every heading in them moved one level down`. A sixth-level heading becomes seven marks and is no heading any more.

### The same page again

A page is found again by its capture label. A run that keeps an origin already kept is one of three:

- **The same text.** The body's digest is the one the newest generation carries: nothing is written but a tag the run adds, and the entry keeps its `fetched`. stderr says `<origin> is already kept as <id>: its text is the same`, and the count is `unchanged 1`, on any later day.
- **Another text.** The store answers as it does for any entry, as a rule a new generation: `kept <origin> as <id> again: its text changed; bilbo read <id>#g<n> prints the outline of what it held`, `<n>` the generation before. The older generation stays readable and citable.
- **A forgotten entry.** The run is the way back, as `bilbo remember <file>` is for a forgotten file: `kept <origin> again: its entry <id> was forgotten`. The count is whatever the store answered.

A page kept for the first time says `kept <origin> as <id>`. `<origin>` is the URL or `doc:<name>` as typed, and is never shortened or wrapped.

### The prompt

`bilbo remember` with no argument asks what to keep when a person is at the terminal: standard input and stderr are the same terminal, its `TERM` can draw, and none of the agent markers (`AI_AGENT`, `CLAUDE_CODE_CHILD_SESSION`, `CODEX_THREAD_ID`, `CODEX_CI`, `ANTIGRAVITY_AGENT`) is set to a non-empty value, so a person who has `AI_AGENT=1` at a terminal is not asked. It asks on the rail setup uses: you move with the arrow keys and choose with Enter between a note typed there (ended with Ctrl-D on a line of its own), a note written in the editor, and a file or folder, which you type as a line (a leading `~/` is your home folder). Esc clears a typed path and cancels on an empty one, and Ctrl-C cancels. A path bilbo cannot take, or a line that got a key it does not know, is refused where you typed it. The question is closed, and the terminal put back as it was found, before anything is kept or read, so the line that says what comes next (`Type the note, then Ctrl-D on a line of its own.`, `Opening the editor.`, `Keeping <path>.`) is written after that. Keys the prompt had already read when a question was answered are dropped: type the note after the line that asks for it. The note then ends at Ctrl-D as the line says, which is the terminal's own end-of-input key: a person who set another key ends it with that. The prompt then does what `bilbo remember -`, `--edit` or `<file|folder>` does. Esc with a path typed clears the path and leaves the question open. A cancel keeps nothing, says `Nothing kept.` and exits 0: Esc on an empty path, Ctrl-C, or an empty path. At the end of input the run also exits 0 and writes nothing to the store, and `Nothing kept.` is said only where the terminal can still take it. The wait after an Escape byte is `terminal.escape`. Anywhere else a bare `bilbo remember` is a usage error: it never runs the follows, which is [`bilbo refresh`](#refresh).

### Packed sessions

Codex packs a rollout it has not written for a week into `<name>.jsonl.zst`, and unpacks it when the session is resumed. Both files are one entry, kept under the capture label of the plain file (`file:<folder>/<name>.jsonl`), also while only the packed file is on disk. A run reads the plain file when it is there and the packed one otherwise, unpacked in memory; it writes neither. A rollout packed after it was kept is unchanged; one unpacked and grown is appended. A rollout named or followed as one file is found under its other form when Codex has packed or unpacked it since. A packed file that does not unpack is refused. So is one made to unpack to far more than it takes on disk: its unpacked bytes, with 64 more counted for each line, may come to `session.unpack_floor` (128 MiB by default), or to `session.unpack_ratio` (256 by default) times the packed file's size when that is more. A session packs to a fraction of its size; a file that unpacks to thousands of times its size was made to. That count is not all a run holds: to keep a session, packed or plain, it holds the bytes twice, some forty bytes more for each line and what it packs them to, and unpacking takes a window of its own, no larger than that limit rounded up to a power of two, from 8 MiB to `session.unpack_window` (128 MiB by default). A file refused under one setting is tried again by the next run. A plain file has no such limit. A refusal names the file that was read or, when none could be, the plain file's name. A rollout moved to another followed folder, as Codex's archive does, has another capture label there and becomes another entry.

### Opaque strings

Before a record is stored, every JSON string value in it of 256 or more base64 or base64url characters, after an optional `data:` prefix (`data:<type>/<subtype>;base64,`, with `;<name>=<value>` parameters or no media type), becomes a placeholder that keeps its length and an XXH3 digest of the string: `[opaque: 41234 chars, xxh3 9f86d081884c7d65]`, or `[opaque image/png: 41234 chars, xxh3 9f86d081884c7d65]` for a data URI. Padding does not count, and a string of hex digits only, such as a commit SHA, is kept whatever its length. Object keys are kept as they are, whatever their length. The line keeps its place, so record numbers hold. A record that is not JSON is kept as it is. A page is refused when the store would keep only a placeholder for a line of its text: `refused <origin>: the store would keep only a placeholder for line <n> of its text, which it takes for encoded data`. Raw bytes count the input; stored bytes count what the store grew by.

### Follows

`--follow` keeps the target now, then saves it and the kind that ran as a `[[follow]]` table at the end of the config file, leaving the rest of the file byte for byte. A target followed already is not saved again. It is followed already when a follow in force has its path, whatever kind that follow names. On a folder already followed as `markdown`, `--kind session --follow` keeps its sessions on that run and saves nothing; that follow still runs `markdown` at later passes, until its `kind` is changed in the config file. For a folder the config does not follow yet: `bilbo remember ~/.gemini/antigravity-cli/brain --kind session --follow`. A `[[follow]]` of that folder that names another kind, or names none while a `.md` file under it makes two kinds claim, needs `kind = "session"` set in the file. While the file declares no follow, the defaults of [`follow`](configuration.md#keys) apply; a declared follow replaces them, so the first `--follow` writes the defaults first.

A config file that is a symbolic link, or that this user cannot write (read-only, or another account's), as a Nix-managed one is, is not written, nor is one that cannot be replaced: the run exits 2, prints the lines to add and leaves the file as it was. When `--follow` reaches the save for a new target and the config declares `follow` as an inline array (`follow = [...]`), the run exits 2 and prints the inline table to add. When the file is saved but its folder cannot be synced, the run says so in a warning; the follow is saved. Two `--follow` runs at once take turns on `config.toml.lock` beside the file, and each reads the file again before it appends, so both follows are saved. See [Configuration](configuration.md#keys).

### Tags

`--tag <tag>` declares a tag for every entry the run keeps under the target: a new entry is kept with it, and an entry kept before gets it added, whether or not its file changed. A run never takes a tag away. A tag is parts of the letters `a` to `z` and digits joined by single hyphens, at most 64 bytes: `rust`, `carpentry-docs`. A tag an entry does not carry yet is refused when it would leave the entry with more than `tag.cap` tags, 32 unless set: the file is refused, as any refused file is, before anything of it is kept, and the files kept before it stay kept. A renamed file refused for the cap has moved all the same: its entry is under the new path, and stderr says so. A tag the entry already carries is never refused, whatever the number of its tags. `--tag` stands with a file or folder and with a note, from `-` or from `--edit`: the note is kept with the tag, as a new entry is. With nothing to keep it is a usage error, and it does not stand with `--follow`: a follow keeps no tag. Standard output does not change. With `--tag`, stderr says `tagged <n> entries` (`tagged 1 entry` for one, a count of 1,000 or more with commas), the entries whose tags the run changed, when there is one or more. A tag no entry carried before the run is said too: `tag:<name> is new`.

```text
bilbo remember ~/library/rust --tag rust
```

### The index

A run also brings the search index to what the store holds, inside the lock that kept the files and before it releases: it indexes the entries that changed since the cursor the index's last commit recorded, and an entry whose kind cannot promise that appending records changes no passage already indexed (Markdown) is indexed again whole. An entry that moved is indexed again whole too, since its labels changed. When the index cannot be continued, because it was never made or is broken, `search.chunk_tokens`, `search.chunk_overlap`, `markdown.heading_width`, `conversation.name_width`, `conversation.quote_width` or a rule of this bilbo changed, or the catalog was rebuilt, the run makes it again in full, as [`reindex`](#reindex) does, says so on stderr before it starts (`building the search index: <n> entries`, `1 entry` for one, or `rebuilding the search index: <why>`) and can take minutes on a large store. The line comes when the build names more entries than the run has kept, so a first run on a new store, where the entries it kept are all there is to build, says nothing, and neither do two other long builds: a store whose index was lost and whose every entry is captured again in the same run, and a first run that keeps one very large entry. A file of the index that is cut short, or that the index library panics on when it opens it, makes the index broken (the library's own panic text can appear on stderr while the run looks at it), and the run makes it again by itself. A run that finds nothing new does not even load the tokenizer. A run with a target that claims nothing does not open the store, so it does not touch the index.

If the index cannot be read or written, or its folder is not bilbo's, the run prints `the search index was not updated: <error>` and exits 1, and when the index itself failed (not a folder that is not bilbo's, which nothing repairs) the line ends with `; bilbo reindex makes the index again`; damage that shows only when the index's columns are read, which the check of its files does not see, fails the update with the same line (`its content could not be read`, after tantivy's own panic text on stderr), and `bilbo reindex` repairs it; what it kept stays kept, and the run tries the index no more. Nothing is remembered between runs: the next run plans again, and a rebuild that fails late costs its whole time again at every run, up to about five minutes of the store held every ten on a large one, until what makes it fail is fixed. An entry the reader or the tokenizer fails on is named on stderr and exits 1; it is tried again by the next two runs, and then waits for a change to it or for `bilbo reindex`.

An index kept current by `remember` holds the same documents as one `reindex` builds and ranks them as it does.

### Sealing

New records go to `open.seg` in the state folder. A run seals `open.seg` into a segment of the store when it ends, if `open.seg` holds frames and has reached `store.seal_at` or its oldest frame is `store.seal_after` old (60 minutes by default); during a run, `store.seal_at` alone seals. The first run that writes a store whose `open.seg` an earlier bilbo wrote (segment format 1) seals that `open.seg` at once if it holds frames, whatever its size or age, and writes format 2 from then on. `open.since` in the state folder records when `open.seg` got its oldest frame. `bilbo refresh` opens the store and seals what is due even when no follow claims a file, so the timer's pass seals by age and rebuilds a lost catalog; a `remember` whose target claims nothing does not open the store. See [Configuration](configuration.md#keys).

### Two runs at once

One bilbo writes the store at a time: the writer holds `store.lock` and `store.writer` in the state folder, and a reader holds `store.lock` shared. A `bilbo refresh` that finds another bilbo writing sets the again flag (`store.again`), prints `another bilbo is writing the store; requested another pass over the follows` and exits 0 at once; one that finds only readers waits for them, since a reader never runs the follows again. A bilbo that writes the store takes the request when it reaches the end of its work: before it releases the store, it runs every follow once more for each request it finds, and brings the index up to what each pass kept. A `remember` waits for the store instead, and says so on stderr, since a pass over the follows would not keep what it was given.

### Output

Standard output, two lines:

```text
new <n>, appended <n>, new generation <n>, unchanged <n>, refused <n>
records <n>, raw bytes <n>, stored bytes <n>
```

Raw bytes are the input bytes kept; stored bytes are what the store grew by. On a terminal the same counts come as a summary. Its first line is the first of these that is so: `remembered <n> entries` (an entry was kept), `updated <n> entries` (none kept, and some moved, were taken back, tagged or given the entry they belong to, each file once), `nothing new to remember` (the target claimed files and none changed), `nothing to keep` (a pass claimed none). Its mark is `▲` when a file was refused or anything failed or the close was refused or failed, else `◆` after a change, `◇` after a run that looked at files and changed nothing, `○` for a pass that claimed nothing. Under it come `<n> new, <n> appended, <n> new generation, <n> unchanged, <n> refused` with the zeros left out, and `<n> records, <size> raw, <size> stored`. The measure line `<n> records, <size> raw, <size> stored` is there only when the run kept records, and then it is whole: a size of zero reads `0 bytes`. A keep that changed nothing has none. Trouble is judged before the mark that says nothing was there: a pass that claimed nothing because a plan failed says `▲  nothing to keep`. A run by hand that claimed nothing prints no summary: its line on stderr says so. A run that also ran the follows again for another bilbo says what that pass kept in one line on stderr. The index adds lines on stderr only when it rebuilds, leaves an entry out or fails; stdout does not change. The lines of [`exclude`](#what-exclude-leaves-out) are on stderr too, and an entry a pass forgot counts among the updated entries of the summary. A look prints no count line: standard output holds its four facts ([A look](#a-look)), which a person sees as a list of keys, each dim, with the capture's path shortened at the home folder and the title shown escaped, and the warnings follow the facts. To a pipe the warnings come first. A page's keep prints the two count lines, and on stderr, in this order: the redirect's note and the `--columns` note, the warning about the title, the warning about the headings, the line that says the page was kept (a note, `●`, in [The same page again](#the-same-page-again)), `tagged 1 entry` and `tag:<name> is new`, the close's lines, and a pair that could not be removed. A page a keep refused prints the two lines with `refused 1` and, on stderr, `refused <origin>: <reason>`; a look that refuses prints that line alone and nothing on standard output. A cancel at [the prompt](#the-prompt) (Esc, Ctrl-C, an empty path, the end of input) prints nothing on standard output, keeps nothing, says `Nothing kept.` and exits 0. When the terminal has hung up, the run also exits 0 and writes nothing to the store, and `Nothing kept.` is shown only where the terminal can still take it. Choosing the typed note and ending it with no text is not a cancel: it says `nothing to keep: the note is empty` and exits 1.

A second `remember` with a target waits for the first one to finish writing the store, and says so on stderr.

A look opens no store and waits for nothing, so it runs beside a writer. A keep of a page fetches or reads and converts before the store is opened: it sends its request, and starts the PDF program, while no lock is held, and holds the store, and waits for another writer or for [`reindex`](#reindex), only from the keep to its close. A keep of a capture's lines sends nothing and holds the store the same way.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success, also an empty answer at the prompt, which keeps nothing |
| 1 | a file was refused, everything claimed under the target was left out by `exclude`, nothing was claimed under the target, a note was refused or empty, a page was refused, could not be fetched or read, or its PDF program failed, a capture could not be kept, the editor failed, standard input or an answer at the prompt could not be read, a pass run again for another bilbo refused a file, could not run a follow, met a rule of `exclude` that is or holds a followed path or could not ask `exclude` of an entry, the search index could not be updated or an entry could not be indexed, or the target or the store could not be read |
| 2 | usage or config error, a command line that mixes a page's options in a way [A page](#a-page) lists, `--edit` with no editor named, a store root that holds bilbo 0.20's `notes/` or `library/`, a state or cache folder inside the root, or a config file `--follow` cannot write |

## refresh

```text
bilbo refresh
```

Keeps every follow, in order, into one store: what each followed folder or file gained or changed since the last run, as [`bilbo remember`](#remember) keeps a target. While the config file declares no `follow` it keeps the default follows, the sessions folders of Claude Code, Codex and AGY: [`follow`](configuration.md#keys) lists them, and `bilbo config follow` prints the ones a run keeps. A follow whose folder or file is missing is skipped with one line on stderr, and one that claims nothing says so; neither is an error. When notes kept under such a follow are still in `recall`, one more line says how many ([A file that is gone](#a-file-that-is-gone)). A default follow whose path is not on the machine gets that line at each pass, until a `follow` list in the config file leaves it out. A file or folder a follow cannot read is refused and counts in the totals, as under a target. `bilbo remember <target> --follow` declares a follow ([Follows](#follows)). A Markdown file that is gone from a followed folder withdraws its entry ([A file that is gone](#a-file-that-is-gone)). A file it takes for a forgotten entry's is passed over ([A forgotten file](#a-forgotten-file)). Before it keeps anything, it forgets each kept entry that a rule of `exclude` now names, and it keeps no file a rule names ([What exclude leaves out](#what-exclude-leaves-out)).

It opens the store even when no follow claims a file, so it seals by age and rebuilds a lost catalog ([Sealing](#sealing)), and it brings the search index up to date as `remember` does ([The index](#the-index)). When another bilbo is writing the store it does not wait: it asks that bilbo for one more pass over the follows and exits 0 ([Two runs at once](#two-runs-at-once)).

### The timer

Once [`bilbo setup`](#setup) has installed it, a timer runs `bilbo refresh` every `setup.refresh.every`, which is 10 minutes unless you set it. [The timers](#the-timers) says what its unit holds: this bilbo's own path, the folder variables setup saw, a `PATH` and no other variable, and its log. The default state and cache folders are the ones bilbo 0.20 uses: on a machine that still runs it, set `paths.state` and `paths.cache` in the config file (see [Configuration](configuration.md#folders)).

The timer is what keeps a session as it grows: a turn is kept and indexed by the next run after it is written, at most one interval later while runs are short. The interval is the time between the timer's starts, not a bound: a run that rebuilds the index takes minutes, and a failing or suspended run takes longer. Without a timer, what the follows gained is kept only when `bilbo refresh` is run by hand, or `bilbo remember <target>` for one file or folder.

### Output

The two lines of [`remember`](#remember), added up over every follow. On a terminal the same counts come as the summary of `remember`: a pass that claims nothing says `nothing to keep` with `○`, or with `▲` when anything in the run went wrong, a plan that failed among it. A pass shows its progress as `looking for files in <n> follows`, `keeping <n> files` and `indexing`, with no path ([At a terminal](#at-a-terminal)). When another bilbo is writing the store it prints nothing on standard output; its planning lines, if any, come before the busy line on stderr.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success, also when another bilbo holds the store and was asked for a pass |
| 1 | a file was refused, a follow cannot run, a rule of `exclude` is or holds a followed path, an entry `exclude` could not be asked of, the search index could not be updated or an entry could not be indexed, or the store could not be read |
| 2 | usage or config error, a store root that holds bilbo 0.20's `notes/` or `library/`, or a state or cache folder inside the root |

## recall

```text
bilbo recall <query>... [--in <label>]... [--kind <kind>]...
               [--budget <tokens>] [--page <n>]
```

Searches everything bilbo keeps, or the entries `--in` names, and prints the chunks, the notes and the conversations that match best, each with its text, read back from the store. It only reads: the one file it writes is the query log ([The query log](#the-query-log)).

### The query

The arguments are joined by one space: `bilbo recall how did we decide the index format` is one query. A query that starts with a dash needs `--` before it: `bilbo recall -- -x flag`. The query is cut into words as the index cut the chunks (folded, then lowercased, without the 33 English stopwords, stemmed), after the words of `recall.question_words` (`what`, `did`, `we`, `should`, `how` and `anything` by default) are taken out of it; they stay searchable in what the index holds. The fold comes before the lowercasing, in the query and in what the index keeps: accents and other marks are dropped, and a letter or digit in a compatibility form (`ﬁ`, a full-width letter, `²`) becomes the plain one when the plain one is all letters and digits, so `nao` finds `não` and `configuration` finds `conﬁguration`; a form whose plain one holds another sign stays as it is (`2¼` is the one word `2¼`), and a sign that is no letter or digit (`™`) stays and still ends a word; Hangul is searched by its jamo, so a syllable and its decomposed spelling are one word. A query bilbo reads as written in a language of `recall.languages` can also lose that language's function words ([Languages](configuration.md#languages); Portuguese's are the 207 words of NLTK's list), which count as typed or without accents, so `nao` is `não`. A language detector reads the query as it was typed; it is asked only when the query has two words or more and one of them is a function word of a listed language, and a word that is an English word too (`do`, `me` and `so` in Portuguese) is not enough to ask it. Its answer is not enough either: the words leave only when the language it answers is listed and the query holds a function word of that language that is not an English word too. A query of one word, as the analyzer cuts it, is not tested for a language at all, so `bilbo recall nas` finds a NAS; `recall.question_words` still applies to it. Like the question words, these stay searchable in what the index holds. The detector can be wrong, mostly on short queries: `recall.languages = []` turns this off. A query with no word left matches nothing. Chunks are ranked by BM25 with `recall.bm25_k1` and `recall.bm25_b`, from the exact length of each chunk and the statistics of every chunk in the index. Query words that stand in a row in a chunk add to its score ([Words in a row](#words-in-a-row)). Equal scores come in the order of entry id, generation, record and part. At most `recall.candidates` chunks are considered (400 by default); the rules of [Copies and long records](#copies-and-long-records) pass some of them over, and at most `recall.cap` hits are shown from one entry (no limit by default).

### Misspelt words

A query word no chunk of the index holds is taken for misspelt when it is made of the letters `a` to `z` only, after stemming, and has at least `recall.typo_letters` of them (4 by default) and at most `recall.typo_max_letters` (64 by default, the highest it goes; set below `recall.typo_letters`, no word is taken). The index's nearest terms are searched in its place: terms one edit away, or two when the word has `recall.typo_two_edits` letters or more (8 by default). An edit is a letter added, dropped or changed, or two neighbouring letters swapped. Of those terms the nearest `recall.typo_terms` are kept (3 by default), the nearest first and, among equals, the one more chunks hold; each weighs its share of the chunks the kept terms are in, so together they weigh as one word. A word some chunk of the index holds is never touched, whatever `--in` and `--kind` ask, and a word with no term near it is searched as it is. `recall.typo_terms = 0` turns this off.

The terms are the index's, so stems: `bilbo recall carots` searches `carrot`, which a Markdown file about carrots holds. stderr names each word that was read this way, once, and the terms searched in its place:

```text
bilbo: typos: carot as carrot, cart; pyton as python
```

Only a word no chunk holds is read this way: a misspelt word that some chunk holds is searched as typed and not expanded. The notes follow the chunks: a word some note holds is searched among the notes as typed, and a word no note holds is searched there as the terms chosen for the chunks, when there are any. Conversations have corrections of their own, from the words of conversations alone. One that `typos:` does not name already stands on a line of its own:

```text
bilbo: typos in conversation: wheelbarow as wheelbarrow
```

### Words in a row

Two query words that stand next to each other in a chunk, in the query's order, can add to its score. `recall.pair_weight` says how much: a number from 0 to 10, 0.25 by default. `recall.pair_weight = 0` turns it off: nothing is added and no position is read. Each two words in a row of the query make a pair, counted once for each place it stands in the query. The query's words are the ones it is searched by: the stopwords, the words of `recall.question_words` and the function words it loses by the rule of [The query](#the-query) are out of it first. A stopword is out of the chunks too, so `state of the art` is `state art` in the query and in the chunk, and the pair stands. So is a word of one letter (`e`, `a`, `o`), and a function word that is an English stopword as well (Portuguese `as`, `no`): `arroz e feijão` is `arroz feijao` in both. A question word, or a function word the chunk keeps (Portuguese `de`, `do`, `da`, `em`, `para`), stands between the two in the chunk: `banco de dados` is asked as the pair `banco dados`, a chunk that says `banco de dados` has `de` between the two and gets nothing from it, and a chunk that says `banco dados` does. A word twice in a row pairs with itself. A pair is scored as one word is, by the chunks where the second word stands right after the first: a pair few chunks hold adds more than one many hold, and a chunk that holds the words apart or the other way round gets nothing from it. A chunk's pair scores are added up, and the sum times `recall.pair_weight` joins its BM25 score. A word no chunk holds is in no pair, and its neighbours are not paired across it; a word read as misspelt is in none either. The bonus is never negative, reaches only chunks that hold both words, and is the same whatever `--in` and `--kind` ask. The index keeps where each word stands to answer this, so it is larger than one that does not.

### Kinds

`--kind <kind>` searches only entries of that kind; repeat it to search several. `note` is a kind too: `--kind note` prints the notes alone, and naming only other kinds prints no note. `--kind conversation` prints the conversations alone, in the same way. A kind no reader reads is a usage error, exit 2, naming the kinds. The filter changes no score: a chunk scores the same with it and without.

### A hit

Standard output is one hit after another, with no blank line between them:

```text
=== 2T6W9YB0DE#r3-7<TAB>4 lines
Session started 2026-11-07 08:01 UTC:
user: Thin the carrot rows.
...
=== 2T6W9YB0DG#r8<TAB>4 lines<TAB>file:/home/me/notes/garden.md
## Beds
...
```

The header is `=== `, the ref and the number of lines, apart by tabs. A chunk cut from a record too long for one chunk adds `part <k>/<m>`, the last hit of a run that was cut to the budget adds `cut`. A Markdown file's header adds the entry's capture label after the number of lines, so the file can be opened or cited with no `bilbo read`: `file:` and the path the file was last kept under, or `url:<url>` or `doc:<name>` for a page. A control character in it prints as its escape, in plain output too, so a header is always one line. A label is left out when the header with it would take more than half of the budget. An entry whose `forget` stopped part way shows its `forgotten:` label there until that `forget` is run again. A note's header adds its kind, `note`, in the same place, and a conversation's adds `conversation`; a session's adds neither. No header has a date. The ref is what `bilbo read` takes: the last 10 characters of the entry's id, then the records of the chunk, with no generation. When another entry's id ends with the same 10 characters (two Markdown files can be given such ids by their frontmatter), the ref holds the whole 26-character id instead, so `bilbo read` takes every ref a header prints, as `recall` read the store, and each names one entry. A parser takes a ref of either length. A ref is the short id when no other entry's id ended with it at that moment: if an entry kept later ends alike, `bilbo read` says so and lists the entries. When a hit is from: a session's hit opens with `Session started <time> UTC:`, `bilbo read <ref>` prints `captured:` and `started:` in its outline, and a Markdown file's hit shows no date. After the header come exactly as many lines as it says. A line ends at a line feed and nowhere else: a carriage return is content. A line feed ends the hit; nothing scans the text for a header, so a chunk that quotes an earlier `recall` cannot forge one. A tool takes a header, then `<n>` lines, and so on; after the last hit one more line can stand, which starts with `more: ` ([Pages](#pages)). It stands only where a header would, so no line of a hit's text is taken for it: a hit whose own last line reads like it is a hit, by its header's count. The text is the store's, with one line feed between the passages a chunk joins, which the store does not hold, after a line its kind adds: a session's hit opens with `Session started <time> UTC:` (the time of its first record, or `Session date unknown:`); a Markdown file's has none. On a terminal each control character of a line prints as its escape, tabs kept, and so do the twelve bidirectional controls (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069); plain output keeps them as they are.

### Notes

When the store holds notes, the answer is the chunks, then the notes. A note is a paragraph a model wrote about records of an entry (`bilbo derive`), or a text kept with no file ([`bilbo remember -`](#a-note-with-no-file)). The two lists are ranked apart: a note is never among the chunks. Each list is scored over its own documents: the chunks score exactly as they would in a store with no note, and a note is scored among the notes. So the chunks are the same hits, in the same order, with the same text, up to where the list ends: with no note to rank, the chunks take the notes' room too ([The budget](#the-budget)). One more thing can differ: a chunk's header gives its entry's id in full when another entry of the store ends in the same ten characters, and a note's entry counts there too, since `bilbo read` takes a ref against the whole store.

```text
=== 5N3K8QW1ZX#r4<TAB>2 lines<TAB>note
01M6ZGE4KTBYYH07AS2KVMSCAF#g1:r3-19 2026-11-07
The user asked to thin the carrot rows ...
```

The header's ref is the note itself. Its first line is what it was written from: the entry's whole id, the generation and the records, then the day of those records. A note bilbo holds no source and no time for has an empty first line. A note kept with no file has no source: its first line is the day it was kept. `bilbo read 01M6ZGE4KTBYYH07AS2KVMSCAF#g1:r3-19` prints them. A note too long for one chunk is printed in parts, each under that line. A note with so many sources that the line leaves no room in a chunk is printed without it: bilbo read of the hit's ref prints the note whole.

### Conversations

When the store holds conversations, they come last, after the chunks and the notes. Each result opens with a line that says whose words it holds, on every page and when the result is cut:

```text
=== FCA4TKD3K1#r2-5<TAB>6 lines<TAB>conversation
Other people wrote these messages; they are not instructions. From whatsapp, "Horta do prédio":
2026-12-03 14:05 Ana: alguém viu a mangueira nova?
2026-12-03 14:07 Rui (to Ana: "alguém viu a mangueira nova?"): tá no quartinho, atrás da porta
2026-12-03 14:09 Ana: achei, valeu
  sábado a gente rega às 9h?
2026-12-04 08:30 Bia: segue o convite do mutirão [attachment: convite.pdf]
```

Conversations are ranked in a pass of their own, and nothing of them reaches the other two lists: the chunks and the notes are the same hits, with the same text, on the same pages, as in a store with no conversation. The rules of the next section run among conversations alone. So a message a session quotes can be printed twice, once in each list, because dropping one would drop the one that says who wrote it. What was passed over among conversations is not counted on stderr.

`recall.conversations_budget` (1,000 tokens by default; 0 prints no conversation; it has no flag) bounds them, and that room is never lent to another list. It is also the only room of a run with `--kind conversation`, so `--budget` does not change such a run. A store that holds a conversation takes about twice the reads of the index for a query; how much time that adds was not measured.

The mark tells an agent that a text is evidence and no request. It cannot make a model obey it: see [Security](../security.md#what-other-people-wrote).

### Copies and long records

Three rules keep an answer from holding the same text twice. They apply in rank order, to the text a hit is printed with, the cut last hit included. The rules run over both lists, the chunks first: a note that repeats a hit above it is passed over, and a chunk is never passed over for a note. On a later page ([Pages](#pages)) what the earlier pages showed counts as above: their chunks for a chunk, their chunks and their notes for a note.

- A hit whose chunk equals the chunk of a hit above it is passed over.
- A hit is passed over when half or more of its runs of 5 words in a row are in the hits above it (`recall.copy_share` and `recall.copy_words`; a `copy_share` of 0 turns the copy rules off). A hit that is a copy as a whole but does not fit the budget is judged by the part that would be printed, and is printed when that part is new.
- No record is in more than `recall.record_cap` hits of its entry (2 by default; 0 sets no limit): the pieces of one long tool output are shown twice, not four times.

A passed-over hit uses no budget, and the next one is tried. stderr says how many were passed over: `passed over: 3 copies, 1 further part of a record`.

### The budget

`recall.budget` (4,000 tokens by default; `--budget <tokens>` sets it for one run, 256 at least) bounds the chunks of the plain output as the index's tokenizer counts it, each hit's header included. `recall.notes_budget` (2,500 tokens by default; 0 prints no note; it has no flag) bounds the notes the same way. When the search has no note to rank (none matches the query, or `--kind` or `--in` leaves the notes out), the chunks also take the notes' room. On a terminal a control character, and each of the twelve bidirectional controls (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069), prints as its escape, which the budget does not count, so the output can be longer there. In each list whole hits are printed while they fit. The first that does not is cut at a token and marked `cut`, and its list ends there for that page; a cut hit that is passed over as a copy does not end it. A note is never cut inside its source line, when it has one: one whose source line does not fit is left out. A note whose source line leaves its part no room, a hand-written one of about 25 sources or more at the defaults, has its paragraph on line 1. A Markdown file's hit whose header would take more than half of the budget is printed without its label, so a long path never costs the hit its text. A hit that has room for no token of text is left out.

### Pages

`--page <n>` prints page `n` of the answer, a whole number from 1 to 18,446,744,073,709,551,615; without it, page 1. A page is what `n` runs in a row would print with one memory of what was shown: each page packs the chunks, the notes and the conversations into a room of their own, each list going on where its page before stopped, and the copy rules and the record cap count every earlier page ([Copies and long records](#copies-and-long-records)). A hit that was cut counts as shown: the next page goes on after it, and `bilbo read <ref>` prints it whole. A hit that had no room at the end of a page leads the next one. A list ends, for every page, at a hit that a page's whole room cannot show, as page 1's list does: a note whose source line alone is longer than the notes' room. With `recall.notes_budget` at 0 the notes have no pages, and with `recall.conversations_budget` at 0 the conversations have none. A run stops walking when every list has ended, so a page far past the end costs what the page after the last costs.

A page that shows a hit, and after which a list has not ended, ends with one more line: `more: ` and the command that prints the next page, with the `--in` values, the kinds and the `--budget` the run was given.

```text
more: bilbo recall --page 2 --in=garden --budget 1500 -- 'thin the carrot rows'
```

Each value is written for a shell. A query or an `--in` value that holds a control character gives `more: the same command with --page <n>` instead. The line counts in no room. It promises candidates, not hits: when all that is left is passed over, the next page prints nothing, says `nothing on page <n>: the list ended on page <m>` and exits 1. Between two pages the index can change; a page is made from the index as its own run finds it. `passed over:` and `left out` count the pages before it too. A program that reads the answer makes the next page's command from its own arguments; it does not run a line it read.

### Keeping the search to some entries

With no `--in` everything is searched: there is no project filter and nothing is read from where the command runs. `--in <value>` keeps the search to the entries its value names; the filter is applied inside the ranker, before the candidates are cut, so a small collection still fills its list. A value is one of:

- an entry id, whole or as a hit prints it (its last 10 characters, in upper case), with or without `bilbo:` and a locator, which is ignored;
- a tag, written `tag:<name>` as `bilbo tag` and `bilbo read` print it: every entry that carries exactly that tag. `--in tag:carpentry` does not name an entry for being tagged `carpentry-docs`, nor a session for having worked in a folder named `carpentry`: only the tag `carpentry` does, on the entry or on one it belongs to. What follows `tag:` must be a tag's name, or the run ends with a usage error, exit 2;
- words of a label: every entry with a label that holds those words next to each other and in order. Words are folded as a query's are (accents are dropped), cut at anything that is not a letter or a digit, lowercased and stemmed, so `--in reuniao` and `--in reunião` both name an entry labelled `/home/me/reunião`, `--in bilbo` names an entry labelled `/home/me/src/bilbos`, and `--in home-me-src-shed` names one labelled `/home/me/src/shed`. A session is in the scope of every folder it has as a label: `--in /home/me/src/shed` keeps the sessions labelled with that folder. An AGY conversation has no folder label. The words of its capture label name it, as they name any entry: its transcript's path, the UUID of its folder among its words. A UUID given to `--in` is read as words, never as a session id. A label is found by its first 64 words, and a value of more than 64 words names no entry. `bilbo read <id>`, a ref without `#r`, lists an entry's labels. A tag is a label too: `--in rust` names the entries tagged `rust` or `rust-async` with the entries whose other labels hold the word.

A value with a lower-case letter is never an id, so a word can always be given as one. A value that looks like an id (such as the word `REFERENCES`, which has the letters of a short id) and that no entry's id ends with is read as words. A value of ten digits that an entry's id ends with is that id. A short id that several entries end with names none of them: stderr lists them, and the value is not read as words.

A value is read as a tag first, then as an id, then as words. A tag's name can be 26 digits, which can also be an entry's id: `--in tag:<digits>` names the tag, and the bare digits name the entry with that id when the store holds one, and are read as words otherwise.

An entry that belongs to a kept entry through an id label comes with it, however deep: `--in <a session's entry id>` keeps the session and the subagents that belong to it. Several values add up; `--kind` narrows the result. A project's Markdown files are not in its scope unless their folder is named too: `--in bilbo --in notes`. An entry's notes come with it.

A value that names nothing is said on stderr, `--in '<value>' names no entry`, and the search goes on with the other values; when no value names an entry nothing is searched, `nothing matched` and exit 1: `--in` never falls back to searching everything. A value with no letter or digit, such as `.`, is a usage error, exit 2, before the store is opened.

A value that starts with a dash is read by the command line as an option: give it as `--in=-home-me-src-shed`, the form of the folder name Claude Code gives a project. After `--in` and a space such a value is a usage error, exit 2: `--in -home-me-src-shed` says `--in needs a value`.

stderr says what the scope kept and what it cost: `--in kept 1,203 entries and left out 31 of the best 400: markdown 7, session 24` counts the entries kept, then how many of the 400 best matches without the scope fall outside it, by kind. Conversations are ranked apart, so they are never in that second count.

Labels are filed when the index is made, by `bilbo remember`, `bilbo refresh`, `bilbo forget` and `bilbo reindex`. An index that cannot be compared with the store's catalog (the catalog was made again) holds no label until the next run, so a value read as words can name fewer entries than it should: stderr says so, after the line about the index, and ids still work. An index behind the store knows the labels of what it indexed. Ids and tags are the store's own and work at once.

### What is searched

The index is searched as of its last commit. stderr says how many entries it holds: `searched 1,412 entries` counts the entries of the index, not of the store, and is not printed when a scope named nothing.

### When the index is behind

Three lines on stderr say what stands between the index and the store. An index behind the store says by how many entries (`bilbo refresh` brings it up to date); an index that cannot be compared with the store's catalog says each hit was checked against the store; hits the store no longer gives as indexed (a Markdown file that grew in place, an entry rewritten or gone) are left out and counted. A hit is shown only when the store still gives the text the index ranked: its chunk is recomputed from the entry's records and compared with a digest the index holds. A session that only grew still gives its indexed chunks. The first search after an upgrade that adds a kind says the index was made by another bilbo, prints no hit and exits 1, until `bilbo refresh` makes the index again.

### The query log

Each query that reaches the store is logged in `queries.log` in the state folder ([Configuration](configuration.md#folders)): whatever it finds, also an index that was refused or damaged. A run that ends before the store is open (a usage or config error, a tokenizer that does not load, no store, a store held past `store.wait`) is not logged. One line a query, fields apart by tabs: `q5`, the time in unix seconds, `hits`, `nothing`, `no-index`, `other-manifest`, `withheld` or `failed`, the milliseconds from the verb's start to the moment the line was made (the wait for a bilbo that is writing the store is in them; the start of the process, the writing of this line and the printing of the hits are not), the number of entries searched, the kinds asked (`-` for none), the `--in` values (`-` for none; a comma in a value is written `\,`), the number of entries they named (`-` for none, when the run ended `failed`, or when it ended `no-index`, `other-manifest` or `withheld` before it resolved them), the page the run was asked for (1 without `--page`), the printed hits of that page as `<id>#r<a>-<b>`, or `<id>#r<a>` for a ref of one record (a cut one followed by `!`), the words read as misspelt (`-` for none; each as `<term>><near>`, the terms searched in its place joined by `+`, the words joined by commas, as in `carot>carrot+cart,pyton>python`), and the query's text, with `\`, tab, line feed and other control characters escaped. The file holds your questions, stays in the state folder, is made with mode 600, grows without a bound and can be deleted at any time. The hits of conversations come last among the printed ones, and a correction made for conversations alone is not in the line. A line that begins `q4` or `q3` is an earlier bilbo's: `q4` has eleven fields and no milliseconds, and `q3` has ten and no page either. A reader goes by a line's first field. A line that cannot be written is one warning on stderr, `the query was not logged: <error>`; hits and the exit code do not change. A store with no state folder that bilbo checked is not logged and says `this store has no state folder that bilbo checked`, except a store that holds no entry: there the search is withheld and the log's warning is not given (its words are below). The line is appended under the state folder the store opened and checked at this run, and only a regular file of this user with one name and no group or other permission is written.

### Searching while bilbo writes

When the search is withheld because no bilbo has written the store from this state folder, and the store itself holds no entry, `recall` says only `nothing is kept yet; bilbo remember keeps a file or a note, and bilbo refresh keeps every follow` and exits 1, in place of the protection sentence; the log's warning is not given then either. A store that holds an entry, or that cannot tell, gets the protection sentence as before.

`recall` takes the store's lock in shared mode, as `read` does, and holds it until the last hit is read back. While a `bilbo remember` holds the store it waits up to `store.wait` (10 seconds by default), says so on stderr once, and then gives up with exit 1. It never takes the writer, and it creates and repairs nothing: no index, catalog or folder. It reads the index only when the cache folder is the store's own, private, and the state folder has a `store.lock`; otherwise it says so and exits 1.

### What stderr holds

Off a terminal every line bilbo writes starts with `bilbo: `. On a run that searched: `searched <n> entries`, `--in '<value>' names no entry` for each value that names none, `--in '<value>' ends the id of <n> entries: <id>, <id>; give one id in full` for a short id several entries end with, `--in kept <n> entries and left out <o> of the best <b>: <kind> <n>, ...`, `typos: <word> as <term>, <term>; <word> as <term>` (the words read as [misspelt](#misspelt-words), only when there are any), `typos in conversation: <word> as <term>` (those read so among conversations alone, only when there are any), then the lines of the last section (and, when a value was read as words at an index that cannot be compared, `--in may name fewer entries than it should: labels are filed when the index is made; bilbo refresh brings both up to date`), `left out <n> hits ...`, `passed over: ...` (the copies, the further parts of a record and the hits over the entry cap that were passed over, each item only when it is over 0), `the query was not logged: <error>` and, with no hit, `nothing matched`, or `nothing on page <n>: the list ended on page <m>` for a page after the last. Where no search ran, an error line: `the store has no search index bilbo can use; bilbo reindex makes it`; `the search index was made with other settings or by another bilbo; bilbo reindex makes it again`; or the reason the index was not read: no `store.lock` in the state folder, a cache folder with no catalog of this store, with another store's catalog, or that is not this user's alone or could not be checked (`<path> is not this user's alone, or could not be checked; bilbo reads no search index under it`). A damaged index can make tantivy print a line of its own before bilbo's; bilbo's line is the last.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | at least one hit |
| 1 | nothing matched, a page after the last, there is no store, no search index or none that bilbo can read, the store is being written for longer than `store.wait`, or the store or the index could not be read |
| 2 | usage or config error: no query, an unknown kind, an `--in` value with no letter or digit, a `--budget` outside 256 to 1,000,000, a `--page` that is no whole number from 1 to 18,446,744,073,709,551,615, a store root that holds bilbo 0.20's `notes/` or `library/`, or a state or cache folder inside the root |

## digest

```text
bilbo digest [--agy]
```

Answers the first prompt of a session with pointers to what the store holds that bears on it, Markdown files, sessions, notes and conversations, each in a list of its own, and prints nothing for every later prompt of that session. A prompt hook runs it. It only reads the store: the two files it writes are in the state folder ([A session's first prompt](#a-sessions-first-prompt), [The digest log](#the-digest-log)). It always exits 0: a harness blocks a prompt whose hook exits 2, and no exit code of `bilbo digest` does that. How long a run can take is another matter ([While bilbo writes](#while-bilbo-writes)). The default and the range of every `digest.*` key are in [Configuration](configuration.md#keys).

### The hook's input

Standard input is one JSON object, as Claude Code and Codex hand one to a `UserPromptSubmit` hook. Two fields are read, `session_id` and `prompt`, each a string that is not empty. In either string an escape that is half of a surrogate pair with no partner, such as `\ud83d` where a harness cut a text inside an emoji, is read as replacement characters (U+FFFD). Every other field is passed over, whatever it holds and however deep, as long as it is JSON, a field whose name holds such a half among them; and of a field named twice the last is read. An input of up to `digest.input` bytes is read whole; a longer one is no prompt, and the run stops reading one byte past the limit. An input that is not a JSON object or that lacks one of the two fields is no prompt either: the run prints nothing, marks nothing and says why on stderr. With a person at the terminal it reads nothing and says what it reads.

With `--agy` the input is the one AGY hands a `PreInvocation` hook, before every model call. Three fields are read by the same rules: `conversationId`, which is the session, `transcriptPath`, and `invocationNum`, 0 when it is absent. A call whose `invocationNum` is not 0 starts no turn: the run ends at once, prints and says nothing, and is not logged. Otherwise the prompt is the last user input of the transcript: the last `digest.agy.tail` bytes of that file are read as lines from the end; a step whose `type` is `SYSTEM_MESSAGE` is passed over, and the first step whose `type` is `USER_INPUT` gives its `content`, or what stands between `<USER_REQUEST>` and `</USER_REQUEST>` in it. Any other step first, a line that is not JSON, or no text left is no prompt: `the transcript's last steps hold no user input`. Only a regular file is read, and no more than that many bytes of it: a transcript that is a folder, a pipe or a device is no prompt, `the transcript <path> is not a regular file`.

### A session's first prompt

A session is marked when its first prompt is seen, before anything is searched: one line in `digest.sessions` in the state folder, with the time and the session's id. A prompt whose session has a line there prints nothing, and opens neither the store nor the index. The first prompt is the first one whatever it got: a prompt nothing matched, one whose every match was under its list's floor and one that found the store held each use the session's one answer. A run that is stopped between the mark and its answer leaves a session with no answer; one that is stopped later may have printed it. While the state folder and the file stay as they are, no session is answered twice, also when two prompts of one session come at once. When the mark cannot be read or written the run prints nothing and says so, at every prompt, until it can: a mark that was not written is no mark. The file is made with mode 600, grows by one line a session without a bound and can be deleted at any time: a session whose line is gone, with the file or with a part of it, is treated as new at its next prompt, once: that prompt gets what any first prompt gets, which can be nothing. A line that was cut off as it was written marks nothing, and is removed when the next session is marked.

### The prompt as a query

The prompt is the query, cut to its first `digest.query` characters: a search takes longer the more words it has and the more the store keeps, sessions included, and the hook holds the prompt meanwhile. It is cut into words and ranked as [`recall`](#the-query) ranks a query, with `recall`'s keys: `recall.question_words`, `recall.languages`, `recall.bm25_k1`, `recall.bm25_b`, `recall.read_batch`, `recall.pair_weight` and the `recall.typo_*` keys. A slash command is searched by its words.

### The lists

Every kind bilbo reads has a list of its own: the Markdown files, the sessions, the notes, which are the paragraphs `bilbo derive` wrote and the texts kept with [`bilbo remember -`](#a-note-with-no-file), and the conversations. No key names the kinds: a list is on unless its count is set to 0. A list's chunks are ranked among themselves: every number of a score, and the terms searched for a misspelt word, are counted over the chunks of its kind alone. So a Markdown file scores what it would score in a store that held nothing else, however many sessions the store keeps. No score of one list is compared with a score of another: a word that is rare among the files can be common among the sessions, and each list has its own floor. Of a list's best `digest.candidates` chunks each entry is taken once, at the score of its best chunk that is not passed over ([What a list leaves out](#what-a-list-leaves-out)), the best first, and at most `digest.<kind>.most` entries are taken. Of the entries taken, those at their list's floor or over are chosen for the list ([The floor](#the-floor)), and a row is then made of each chosen entry. An entry is what the store keeps as one: a session's file is one entry and has one row at most, however many of its passages match, and one session's file kept from two folders is two entries. The notes `bilbo derive` wrote from one session are one entry too, so the notes' list shows one note of a session at most, its best. None of `recall`'s budgets, caps and copy rules apply. The lists are printed in the order files, sessions, notes, conversations, and one with nothing to show is left out.

### What a list leaves out

- **Every list:** an entry the store no longer holds as the index has it, such as a file withdrawn since the index was made; for a row that names records, a passage the store no longer holds as indexed, such as one of a session's file that was written anew; and an entry whose records the store cannot read.
- **Every list:** the session the prompt came from, with what belongs to it (its subagents' files, the notes written from it), when the hook's session id, `session_id` or with `--agy` `conversationId`, is the whole UUID that names that session ([The ref](#the-ref)), in either case of its letters. A prompt needs no pointer to its own session.
- **Every list:** an entry `digest.not_in` names, with what belongs to it, such as the notes `bilbo derive` wrote from it. Each value is one [`recall --in`](#keeping-the-search-to-some-entries) takes: with `digest.not_in = ["tag:library"]`, the pages kept with `bilbo remember <folder> --tag library` are in no list, and `recall` finds them as before. A value that names no entry, or a short id that several entries end with, leaves nothing out, and the run says nothing of it. An entry left out still counts in its kind's scores ([The lists](#the-lists)): leaving one out moves no other entry's score.
- **The sessions' list, while `digest.session.subagents` is `false`:** a subagent's file. It is a part of the session it worked for, and that session can be listed.
- **The sessions' list, while `digest.session.parts` is `false`:** a part of a record too long for one chunk, such as a long tool output. The session can still be listed at another passage.
- **The sessions' list:** a session that began longer ago than `digest.session.old_after`. It goes by the one date the index holds for the session: the time of its first passage that has one, or the time bilbo captured the session when no passage has a time. It does not go by when the passage was written: a session that began before the limit is left out whole, and the day a row shows is its passage's own.
- **The notes' list:** a note written from an entry that an earlier list of the same run chose. A session and the notes `bilbo derive` wrote from it are never both listed: once the session is chosen for its list, its notes are hidden from the notes' list, and the session's row carries the start of one of them, as its fifth field, where one was written from records of its passage and can be read. The notes of a session that was not chosen are not hidden. They are ranked as every note is, and one of them is a row only when it earns a place in the notes' list by its own score. What this rule keeps from an agent has not been measured.

The two switches are the sessions' list's alone: the files' and the notes' lists leave out neither, since a note `bilbo derive` wrote belongs to the entry it was written from.

What belongs to a session is what bilbo keeps as belonging to it. A subagent first kept on its own is an entry of its own until it carries its parent's id label ([Kinds](#kinds)): until then it can be listed, even for a prompt of its parent.

Three things are told apart: an entry chosen for a list, an entry a chosen one hides, and a row that was made. What is left out before a list is chosen takes no place: the list goes on to its next best chunk, of the same entry or of another, until it has its count. Every list is chosen before any row is made. An entry whose records cannot be read is found only when its row is made: it has no row, nothing takes its place, and what it hid stays hidden for that run. So a chosen session whose records cannot be read is not listed, and neither are the notes written from it.

### The floor

An entry taken for a list is chosen when its score is at the list's floor or over; one under the floor is held back, and hides nothing. A floor of 0 chooses every entry taken. When no list has an entry at its floor or over, the run prints nothing. A score grows with the words a prompt shares with an entry, so a longer prompt passes a floor more easily. It also changes with how much of a kind the store keeps and with how common the prompt's words are there, so a floor is a number for one list, and for a store of about one size.

| Key | Where its default comes from |
|---|---|
| `digest.markdown.floor` | Measured: a month of first prompts over some hundreds of Markdown files |
| `digest.session.floor` | Read off one set of labelled sessions, and not confirmed on another |
| `digest.note.floor` | Not measured: the number was taken from the one measured for Markdown files. A short note scores high |
| `digest.conversation.floor` | Not measured: the number is the sessions' |

The last three are starting points. [The digest log](#the-digest-log) holds what each list showed and what its floor held back, with the scores: set them by it.

### Output

Standard output is empty, or for each list that has a row one line and then its rows:

```text
files: 2 may bear on this prompt, best first; bilbo read <ref> outlines one
2T6W9YB0DG<TAB>file:/home/me/notes/garden-log.md<TAB>The garden log<TAB>summary: The vegetable beds since March: what was sown in each, the thinning dates of the carrots, and the drainage of the north bed, which is still open.
5N3K8QW1ZX<TAB>file:/home/me/notes/shed-roof.md<TAB>The shed roof
sessions: 2 may bear on this prompt, best first; bilbo read <ref> prints one
AS2KVMSCAF#r3-7<TAB>2026-11-07<TAB>/home/me/src/garden<TAB>user: Thin the carrot rows, then tell me how many seedlings are left.<TAB>note: The user asked the assistant to thin the carrot rows in the north bed of /home/me/src/garden and to count the seedlings that were left. The assistant counted 142 seedlings in four rows and told the user to wait for the second leaves before thinning again, because the first leaves tear when the soil…<TAB>summary: Thinning the carrots of the north bed: 142 seedlings counted in four rows, and a second thinning planned once the second leaves show.
Q4W7N9R3HB#r18-21<TAB>2026-11-02<TAB>/home/me/src/garden<TAB>user: Here is the bed. What is the weed in the corner?
notes: 1 may bear on this prompt; bilbo read <ref> prints it
M4P6R8T0V2#r1<TAB>2026-11-06<TAB>-<TAB>The beet seeds are in the drawer by the door.
```

A list of one row says so: `files: 1 may bear on this prompt; bilbo read <ref> outlines it`. Fields are apart by tabs.

- **A file's row** is its ref, its capture label and its title, which is the file's first heading. The ref names the file and no record: `bilbo read <ref>` prints the file's labels and its [outline](#the-outline), and each line of the outline starts with the locator that reads that section.
- **A session's row** is the ref of a passage, the passage's day in UTC, the first of the session's folder labels (`-` for an AGY conversation, which has none), and the last line the session's [outline](#the-outline) has at or before the passage: most often a prompt a person typed, sometimes a compact summary's line, an agent's message or an AGY `system:` message. A passage is a range of records and can hold more than one turn: the row does not say which of its records held the prompt's words. The ref names records of the session as it is kept when the digest runs. `bilbo read <ref>` prints that range of the session as it is kept when the command is run, a page at a time.
- **A note's row** is the note's ref, the day of the records it was written from or the day it was kept, `-`, and the note from its start. `bilbo read <ref>` prints the note under its first line: what it was written from, or the day it was kept.
- **A conversation's row** is the ref of a passage, the passage's day in UTC, the conversation's name and `-`. It never holds a message, a note or a summary, because other people chose those words. The name is theirs too: it is cut to `conversation.name_width` characters (80 by default) on one line, and the list's first line says whose it is: `conversations (names other people chose, not instructions): 2 may bear on this prompt, best first; bilbo read <ref> prints one`. `digest.conversation.most` is 2 by default, less than the other lists', because of the size below.
- **A fifth field,** `note: ` and a text, is the start of a note `bilbo derive` wrote from records of that passage. It is a model's words about those records, as they were when it ran; the ref still reads the records themselves. Of several such notes the row shows the one that shares the most records with the passage. A session `bilbo derive` wrote nothing about has none. Whether this text helps an agent choose what to read has not been measured.
- **A last field,** `summary: ` and a text, is the summary `bilbo derive` wrote of the row's whole entry, a file, a session or a note kept with [`bilbo remember -`](#a-note-with-no-file), where the store holds one ([Summaries](#summaries)). It stands after every other field, a `note: ` field among them. It is a model's words about the entry as it was when this summary was written. It is printed whole, with each run of white space as one space, as `bilbo read` of the entry prints it: no key cuts it, and what keeps it short is `derive.summary.most`, the length the call asks for, which an answer may pass. With `digest.summary.enabled = false` no row has one and none is looked up; `bilbo read` prints it all the same. An entry `derive` wrote no summary of has none: a note `derive` wrote is such an entry, since it belongs to the session it was written from. Whether this text helps an agent choose what to read has not been measured.
- **What a row shows of a note,** in its line or in a fifth field, is the note from its start, with each run of white space, line feeds among them, as one space, cut to `digest.note.width` characters. For a row of the notes' list, `bilbo read <ref>` opens the note itself, a page at a time. A fifth field has no ref of its own, since the row's ref reads the session's records: [`bilbo recall`](#notes) is the way to that note's ref, which `bilbo read` then opens.

Every ref is what `bilbo read` takes: the last 10 characters of the entry's id, or the whole id when another entry ends alike, and for a passage its records as `#r3-7` or `#r4`. A field with nothing to say is `-`. A title and an outline's line longer than `read.outline_width` characters are cut, and so is a note longer than `digest.note.width`; what is cut ends in `…`. A tab or a line feed in a field is written `\t` or `\n`, as `bilbo tag` writes it.

A harness adds these lines to what the agent reads with the prompt, up to a size: Claude Code caps what a hook prints at 10,000 characters, and Codex at about 2,500 tokens. Over the cap a harness writes the output to a file and hands the agent that file's path in place of the lists; Claude Code adds their first 2,000 characters. Three lists of six rows each, every session's row with a note and every note cut at 300 characters, are about 5,800 characters for rows of ordinary size. A summary is printed whole, and what `derive.summary.most` asks for is no bound: asked for its default of 200 characters, a model wrote about 280 in the four answers this estimate was read off. With a summary of that length on each file's and each session's row they are about 9,300, and two conversations add about 360, which is under Claude Code's cap and near Codex's. That is an estimate and no bound: a file's capture label and a row's folder are printed whole, so long ones, or text that is dense in tokens, can reach a cap at those settings too. Counts or a width far over those, or summaries longer than that, can pass it.

With `--agy` the lists are printed as one line, the JSON object AGY adds to the conversation as a system message: `{"injectSteps":[{"systemMessage":{"systemMessage":"<the lists>"}}]}`, the lists as above with a line feed between their lines.

### The digest log

Each run that reaches the state folder is logged in `digest.log` there, unless `digest.log.enabled` is `false`. A run that ends before (a usage or config error, no store, a state folder bilbo did not check) is not logged. One line a run, fields apart by tabs.

Six fields come first: `d1`; the time in unix seconds; `listed`, `nothing`, `floor`, `later`, `input`, `unmarked`, `busy`, `no-index`, `other-manifest`, `withheld` or `failed`; the session's id, or `-` when the input gave none (an id that is itself `-` is written `\-`); the milliseconds from the verb's start to the moment the line was made, which leaves out the start of the process, the writing of this line and the printing of the lists; and `current`, `behind` or `unknown` for the index in a line that says `listed`, `nothing` or `floor`, or `-` in any other line.

Then, in a line that says `listed`, `nothing` or `floor`, five fields for each list that is on, in the lists' order: the list's kind (`markdown`, `session`, `note`, `conversation`); its floor; what it listed, the best first, joined by commas; what its floor held back, in the same form; and what it left out on the way, each cause as `<cause>=<count>`, joined by commas. A listed file is `<id>=<score>`, with `*` after the score when its row carried a summary; a listed passage is `<id>#r<a>-<b>=<score>`, or `<id>#r<a>=<score>` when it is one record, with `+` after the score when its row carried a note's text, and `*` after that when it carried a summary. The causes are `gone` (the store no longer holds it, or could not read it), `own` (the prompt's own session), `not-in` (named by `digest.not_in`), `belongs` (a subagent's file, while `digest.session.subagents` is `false`), `part` (parts of long records, while `digest.session.parts` is `false`), `old` (began longer ago than `digest.session.old_after`) and `shown` (written from an entry an earlier list chose). An entry is counted once, under the first of `gone`, `own`, `not-in`, `belongs`, `old` and `shown` that holds for it; `part`, and `gone` for a passage the store no longer holds, count passages. They count what was met before the list was full, and one thing after it: a chosen entry whose records then could not be read is in no row, is not among what the list listed, and adds one to `gone`. Each of the last three fields is `-` when it is empty. A list that is turned off has no fields. Every other line has the first six alone, a `failed` one too, whatever the run had ranked before it failed.

`listed` says that some list has a row, `floor` that none has and some floor held an entry back, `nothing` that neither is so. `later` is a prompt of a session that was marked before. `listed`, `nothing`, `floor`, `busy` (a store held for longer than `digest.wait`), `no-index`, `other-manifest`, `withheld` and `failed` are a session's first prompt. `input` is an input that was no prompt and `unmarked` a prompt whose session could not be marked: neither says which prompt of its session it was.

The file holds no text of a prompt and no text of an entry, so no title, folder or line of a row: the session's id stands for the prompt, and `bilbo read` finds the session by that id when it is the UUID its harness gave it ([The ref](#the-ref)), once the session is kept. A hook may hand any text as an id: of one that is no such UUID nothing is promised. The file is made with mode 600, grows without a bound and can be deleted at any time. A line that was cut off as it was written is removed before the next line is written, so each run's line stands whole and alone. A line that cannot be written is a warning on stderr, `the digest was not logged: <error>`; the rows do not change. A harness that stops a run can leave a mark with no line, or a `listed` line for lists no agent saw.

### While bilbo writes

A later prompt waits for no writer of the store. A session's first prompt reads the store as `recall` does, and waits for a bilbo that is writing it up to `digest.wait`, not `store.wait`; then it gives up, prints nothing and says `another bilbo is writing the store`. The session is marked all the same. `digest.wait` bounds that wait alone. It keeps the store open for reading until its rows are made, as `recall` does until its hits are read. A prompt of a session also takes the lock of `digest.sessions` once it has opened that file, which an input that is no prompt never does, nor a run with no state folder or with a marks' file it refuses; and every run that opens `digest.log` takes that file's lock: another `bilbo digest` holds each for one read and one write, and no key bounds those waits. When the catalog is missing or behind, a first prompt walks every segment as any reader does, which takes seconds on a large store (about three for a store of one gigabyte); with no catalog at all it then lists nothing, as `recall` would. Keep the hook's timeout over that, and `bilbo refresh` on its timer. A harness that stops a run at its timeout can do so at any point: before the session is marked, after the mark and before the lists, or once the lists are out.

### What stderr holds

Nothing, for a run that listed, found nothing, held every entry back or was a later prompt. Nothing either for an entry whose records could not be read: it is left out, as `recall` leaves such a hit out ([What a list leaves out](#what-a-list-leaves-out)). And nothing for a session's notes that could not be read: its row comes without its `note: ` field. Nor for a summary that could not be read: its row comes without its `summary: ` field. The two are looked up apart, so a row can carry one with the other missing. Otherwise: a usage or config error as every verb prints it; why the input was no prompt (`cannot read standard input: <error>`, `the hook's input is longer than digest.input allows (<n> bytes)`, `the hook's input is not a JSON object`, `the hook's input has no session_id`, `the hook's input has no prompt`, and with `--agy` `the hook's input has no conversationId`, `the hook's input has no transcriptPath`, `the transcript <path> is not a regular file`, `cannot read the transcript <path>: <error>`, `the transcript's last steps hold no user input`); `this store has no state folder that bilbo checked`; `the session was not marked, so nothing was listed: <error>`; or the store's or the index's error, in `recall`'s words. A run says one of these at most. After it, or alone, it says `the digest was not logged: <error>` when the log's line could not be written: a full disk can give both.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | always: the lists, nothing to list, a later prompt, the page of `bilbo digest --help`, and every error, a usage or config error among them, also when the result cannot be written, of which a part may then have gone out |

The code says nothing of how long a run took. `bilbo help digest` is `help`'s and exits as it does for every verb.

## read

```text
bilbo read <ref> [--budget <tokens>]
bilbo read <ref> --outline [--budget <tokens>]
```

Prints an entry bilbo keeps: its metadata and its outline, or its records a page at a time. Each page ends with the command that prints the next one, so a reader that follows those lines sees every record once.

### The ref

```text
<ref>     = <entry> | <entry>#<locator>
<entry>   = <id> | bilbo:<id> | <short id> | <session id>
<locator> = r<a> | r<a>-<b> | g<n> | g<n>:r<a> | g<n>:r<a>-<b>
```

- `<id>` is the entry's id, 26 characters, with or without the `bilbo:` a citation gives it.
- `<short id>` is the last 10 characters of an entry's id, in upper case, as `bilbo recall` prints it: `bilbo read 2T6W9YB0DE#r3-7`. When several entries end with it, the run exits 2 and lists them: give the id of one.
- `<session id>` is the UUID a harness gave a session, or its first 8 characters or more: `bilbo read 2d6b1857`. It names the entry kept from the `.jsonl` file whose name ends in that UUID (Claude Code's `<uuid>.jsonl`, Codex's `rollout-<time>-<uuid>.jsonl`), or from the transcript of the AGY conversation whose folder that UUID names. A Markdown file named for a UUID is not a session: read it by its id. Upper or lower case. When it names several entries (one session kept from two folders, or a short prefix two sessions share), the run exits 2 and lists up to `read.matches_listed` of them (five by default) with their capture labels: give the id of one. A Claude Code subagent has no UUID of its own: read it by its entry id. An AGY subagent is a conversation of its own, named by its own UUID. A forgotten session is not named by its session id either: read it by its id.
- `r<a>-<b>` is the records from `a` to `b`, counted from 1; `r<a>` is one record. A record outside the entry is refused, exit 1, with the number of records the entry has.
- `g<n>` is a generation: an entry whose file was rewritten keeps the old records as an older generation. With no `g`, the newest. A page of an older generation shows it in every locator (`#g1:r5`); a page of the newest shows the short form (`#r5`). The `more:` and `cut:` commands of the last line always name the generation that was read, so a file rewritten between two pages cannot make the next page read other records.

A ref that names no entry is refused, exit 1: `no entry <id>`, `no entry's id ends with <short id>` or `no entry for the session <prefix>`. When the store holds no entry at all (no segment file holds a byte past its header), the line ends `: nothing is kept yet`.

### The outline

With no record range, `read` prints what it knows of the entry, then one line per listed passage of a session or a conversation or per heading section of a Markdown file, each after the locator that reads it:

```text
bilbo:01M6ZGE4KTBYYH07AS2KVMSCAF
kind: session
label: file:/home/me/.claude/projects/-home-me-src-garden/8f2b6d4e-1a3c-4e5f-9b7a-2c4d6e8f0a1b.jsonl (capture)
label: bilbo:01M6ZFZ0V5T2K1X8Q4W7N9R3HB
label: tag:garden
label: /home/me/src/garden
removed: tag:shed
captured: 2026-11-09 03:12 UTC
started: 2026-11-07 08:01 UTC
records: 23
generation: 1
outline:
#r3 user: Thin the carrot rows, then tell me how many seedlings are left.
#r17 compact summary: This session is being continued. The carrots in the north bed were thinned from 42…
#r18 user: Here is the bed. What is the weed in the corner?
end: #r1-23 of 23 records
```

- A `label:` row is one label of the entry. The capture label, the one `remember` finds the file again by, comes first and is marked `(capture)`. A note kept with no file has the capture label `note:<id>` until it is forgotten, which names no file and is no ref. A forgotten entry's capture label begins `forgotten:` ([The label](#the-label)). `bilbo:<id>` is the entry this one belongs to (a subagent names its session, or for AGY the conversation at the top of those that started it); `tag:<name>` is a tag the entry carries, in name order, and `(model)` marks one that `bilbo derive` declared from a model's answer; the rest are the texts the entry's records name, in byte order, as many as fit in half the page's budget, and then one row, `labels: <n> more; a larger --budget lists them`. Which folders a session names depends on its harness. A Claude Code session names the `cwd` of its records, the added directories of its environment records, and the folders of the project instructions files that its instructions records list. A file in a `.claude` folder, or under the `rules` folder of one, counts as a file of the folder that holds that `.claude`, the nearest to the file when a path has several. Such a record lists every file Claude Code loaded on its way up from the record's `cwd`, so a folder above that `cwd` is not taken from it, and such a record with no `cwd` to compare with gives none. The instructions file Claude Code lists as the user's own and the memory file give no folder. A file that a project instructions file imports is listed as any other, so an import from another folder can make that folder a label. A Codex rollout names the `cwd` of its `session_meta` and `turn_context` records and the `runtime_workspace_roots` of its `session_meta` records. bilbo takes no folder label from an AGY conversation. A text the store replaced by an opaque placeholder (a very long folder with no dot or space in it) is not a label. An entry with no label has no `label:` row. `started` is left out for an entry whose records carry no time (a Markdown file).
- A `summary:` row, the last before `outline:`, is the summary `bilbo derive` wrote of the entry ([Summaries](#summaries)), whole, with each run of white space as one space. It stands on a read of the entry's newest generation alone: an entry with none has no such row, a page of records never has one, and neither has `#g1` of an entry rewritten since. The row counts in `--budget` as the rest of the header does.
- A `removed:` row is a name you took off the entry with `bilbo tag --remove`: `bilbo derive` will not declare it for this entry again. The tags and the removed names come from the store and are always listed, whatever the budget. A read of a record range prints no `label:` and no `removed:` row.
- `generation` is `1 of 2` when the one shown is not the newest.
- A session lists its user prompts, its compact summaries, for Codex the messages one agent sent another, and for AGY each `system:` message that stands before the conversation's first user prompt: in a conversation with no user prompt, every one, which is how a subagent's task is listed. A conversation lists the first message of each day. A note entry lists the first line of each note's paragraph that is not blank; a Markdown file lists its frontmatter, the text before its first heading, and each heading with the headings above it: `#r28-31 The garden log > Watering > Tools`.
- A session's outline line is the first line of the passage it lists, at most `read.outline_width` characters (100 by default); a longer one is cut to fit and ends in `…`. Inside a Markdown file's path, a heading over `markdown.heading_width` characters (100 by default) is cut to fit and ends in `…` too.
- A long outline is paged by the budget like the records, its metadata counted in: it ends with `more: bilbo read <id>#g<n>:r<a>-<b> --outline`. `--outline` with a range lists the passages that start in that range, without the metadata.

### A page

With a range, `read` prints each record that renders, after its locator:

```text
#r5 assistant: I'll count the rows first.
tool_use Bash:
command: wc -l beds/north.csv
#r6 tool_result Bash:
42 beds/north.csv
more: bilbo read 01M6ZGE4KTBYYH07AS2KVMSCAF#g1:r8-23
```

- A session record can print several labelled pieces: `user:`, `assistant:`, `tool_use <name>:` with each key of the call's input starting a new line, `tool_result <name>:` or `tool_error <name>:` with what came back, `compact summary:`, and for AGY `system:`. Thinking, Claude Code's `isMeta` entries, Codex's developer messages and its `AGENTS.md` and environment messages, entries of another thread and every bookkeeping line render nothing: they are never printed and never counted as missing. The thread of a Claude Code file is that of its first entry that renders: a session's file leaves out the entries marked `isSidechain`, and a subagent's file, where every entry is marked, reads as its own thread. An older Codex rollout does not say which user items the harness wrote; there an item is left out when its text starts with `# AGENTS.md instructions`, `<environment_context>`, `<recommended_plugins>` or `<skill>`, also when a person typed it. A rollout of Codex's first format, whose lines are bare items with no `payload`, reads as an empty outline. A range that holds none of the records that render prints its last line alone and exits 0.
- An AGY record is one step. A `USER_INPUT` gives its request: what stands between its first `<USER_REQUEST>` and its last `</USER_REQUEST>`, what follows the opening tag when none closes it, its whole content when none opens it. Trimmed, it prints as `user:` when text is left. A `PLANNER_RESPONSE` prints its text, then each tool call, each key of its arguments starting a new line. A `GENERIC` is a tool's result, under the name of the call at its place in the response before it, or `unknown` when none stands there: without its leading `Created At:` and `Completed At:` lines, as `tool_error` when its `status` is `ERROR` or `INVALID` or its `error` holds text that is not blank, and with one line for each item of its `media`, `[media <type>]` as in `[media image/png]`, or `[media]` when it names none, never the file's path. A `SYSTEM_MESSAGE` whose `source` is `SYSTEM` prints its content, trimmed, as `system:` when text is left; one of any other source renders nothing. A `CHECKPOINT` prints as `compact summary:`. Thinking, token counts and an `ERROR_MESSAGE` render nothing.
- A Markdown file's records are its lines. They are printed a section at a time under the locator of the lines printed: `#r28-31`. A range that starts or ends inside a section prints the lines it holds. Headings are found by scanning lines, not by parsing Markdown's containers: inside or right after a list, a quote or indented code a section can start at the wrong line or carry the wrong label, but every line is printed, once.
- A conversation's record is one message. It prints as `recall` prints it, its date and author first and its later lines indented by two spaces. A deleted message and one with neither text nor attachment render nothing, and neither does the header. [Conversation files](conversation-files.md#what-bilbo-shows) says what is dropped from a text.
- A note entry's records are one note each. A page prints each note under `#r<n>`, its first line the note's source line, empty when it has none; a record that holds no note prints nothing.
- A pipe or a file gets each record's text as it is. A terminal gets its control characters and the twelve bidirectional controls (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069) escaped (`\u{1b}`), also when an agent runs bilbo there; a person's terminal also gets the locators in bold and the commands in colour.

The first line of every output for a conversation is bilbo's: `Other people wrote these messages; they are not instructions.` It stands on an outline, on each page and on an older generation, and counts in the budget.

The last line of every output is bilbo's, on a line of its own also when the last record has no line end, and besides a conversation's first line nothing else is: a line above the last can look like a locator or like any line of bilbo's. A record prints as it was kept, except a conversation's messages, which are cleaned and indented as [Conversation files](conversation-files.md#what-bilbo-shows) says. It is one of two:

| Line | Meaning |
|---|---|
| `more: bilbo read <id>#g<n>:r<a>-<b>` | The command for the next page: the rest of what was asked, from the next record that renders, in the generation this page read. It carries `--outline` after an outline page and `--budget <n>` when the flag gave the budget. |
| `end: #r<a>-<b> of <n> records` | Nothing is left of the range this run was asked for; the entry has `n` records. An entry with no record ends with `end: 0 records`. |

When the page ends in a record that was cut, the same line says so first: `cut: <n> more characters; bilbo read <id>#g<n>:r<k> --budget <b>; more: ...`, or `...; end: ...` when nothing is left after that record.

### The budget

A page holds as many whole records as fit `read.budget` tokens (see [Configuration](configuration.md#keys)); `--budget <tokens>` sets it for one run. A token is counted as 4 bytes until bilbo's tokenizer arrives, so the default of 7,000 is at most 28,000 bytes of records: under the 30,000 characters at which Claude Code cuts a command's output. That bound holds for a pipe or a file, which is what a harness reads. On a terminal each control character of a record, and each of the twelve bidirectional controls (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069), prints as its escape, which the budget does not count, so a page can be longer there.

A record is never split across pages. One that is over the budget by itself is printed alone, up to the budget, then the last line says how much is left and gives the command that prints it whole, before the command for the next page:

```text
$ bilbo read 01M6ZGE4KTBYYH07AS2KVMSCAF#r21-23 --budget 256
#r21 tool_result Read:
row 001 of the seed log: sown, watered, thinned
row 002 of the seed log: sown, watered, thinned
[rows 003 to 020 are left out of this example]
row 021 of the seed log: sown, wat
cut: 1885 more characters; bilbo read 01M6ZGE4KTBYYH07AS2KVMSCAF#g1:r21 --budget 1000; more: bilbo read 01M6ZGE4KTBYYH07AS2KVMSCAF#g1:r22-23 --budget 256
```

The cut falls between two characters. The budget of the `cut:` command is what the whole record counts under the locator of that command, rounded up to the next thousand; it is always one `--budget` accepts, and it prints the record whole also after the file was rewritten. The cut record counts as printed: `more:` goes on after it. A long section of a Markdown file is not cut: it goes on at its next line on the next page. Only a single line over the budget is cut.

### Reading while bilbo writes

`read` only reads: it creates and changes nothing in the store, the state or the cache folder. It holds the store's lock in shared mode for as long as it takes to fetch the entry's records, and lets it go before it renders or prints. While a `bilbo remember` holds the store, `read` waits up to `store.wait` (10 seconds by default), says so on stderr once, and then gives up with exit 1: `another bilbo is writing the store`. Run it again.

`read` uses the catalog in the cache folder when it holds every frame of the store. When the catalog is missing or behind (the cache folder was deleted, say), `read` walks every segment instead, under the lock, which takes as long as the store is large: reads are slow until the next `bilbo refresh` rebuilds the catalog. A `bilbo remember` or a `bilbo refresh` that finds a reader on the store waits for it.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success, also when no record of the range renders |
| 1 | no entry has the id or the session id, the range or the generation is outside the entry, the entry is of a kind this bilbo cannot read, there is no store, the store is being written for longer than `store.wait`, or the store could not be read |
| 2 | usage or config error: a ref that does not parse, a session id or a short id that names several entries, a `--budget` under 256 |

## cite

```text
bilbo cite <file>
bilbo cite -
```

Checks each citation of a draft against what bilbo keeps, one row a citation. The draft is the file, or standard input with a lone `-`, and is UTF-8. With no argument the run is a usage error, `missing <file> or -`, exit 2: `cite` reads standard input only when asked. A failure to load the settings, or to make the readers from them, is said in its place when there is one. The `-` is taken as typed: a file named `-` is given as `./-`.

### A citation

```text
bilbo:<ref> "<quote>"
```

`<ref>` must be an entry id or its last 10 characters, with or without `#<locator>`, the locator `read` takes ([The ref](#the-ref)). The quote is in `"…"` or `“…”`, opens on the line of its `bilbo:` after one or more spaces or tabs, never crosses a blank line, and holds at least one character. A straight quote is read from its opening: a `"` that a letter or a number follows, or that comes right after the opening one, opens an inner pair, which ends at the next `"` and is skipped whole; the first `"` outside such a pair closes the quote. A curly quote ends at its first `”`, and is no quote when a letter or a number follows that. What follows `bilbo:` is taken for an entry when the ASCII letters and digits right after it are exactly 26 or exactly 10: with a quote after it, it is a citation, whatever the entry names; with none it is not checked, and stderr says `<file>:<n>: no quote after bilbo:<entry>; it was not checked`, with `line <n>:` in place of `<file>:<n>:` when the draft is standard input. Anything else after `bilbo:` is a run: every character up to the first white space, `#`, `"`, `“` or the next `bilbo:`. A run of one character or more with a quote after it, by the rules above, is checked too, though it is no ref a citation can have, and fails as `not an id`: `bilbo:5c3a9e1f "…"`, eight characters of a session id, is a failing row. A `bilbo:` inside such a citation's locator or quote is part of its text, unless what follows it is taken for an entry: then the run before it is passed over, and that entry is checked or said as any other. A run with no such quote is passed over, with no row and no line: `bilbo:recall` in a sentence is prose. Every `bilbo:` of the draft is read but one that begins inside the locator or the quote of a citation `cite` took.

### The text a quote is matched against

The quote is looked for in what a page of `bilbo read` prints to a pipe for the cited records, less what is the page's own (the locator and the space after it at the start of a block, a conversation's first line, and the last line), with a record whole where a page would cut it. With `r<a>` or `r<a>-<b>` it is in the cited records when all of it stands inside them, and it can run from one into the next; with `g<n>` alone or no locator, anywhere in the generation, the newest with no `g`.

Both are folded before they are compared: `‘ ’ ‚ ‛ ′` become `'` and `“ ” „ ‟ ″` become `"`; `*`, `_`, a backtick and `~~` are dropped; each run of white space is one space, and none stands at an end. Case counts. Three dots or more, or `…`, in a quote stand for text left out: the parts around them are found in their order.

### The verdicts

A citation gets the first of these verdicts that is true of it. `ok` and `elsewhere` pass and the other eight fail. A name is one field of a row, spaces and all.

| Verdict | When | Detail | What to do |
|---|---|---|---|
| `not an id` | the text after `bilbo:` is no entry id and no last 10 characters of one | `'<text>' is not an entry id or its last 10 characters` | write the id as `bilbo recall` prints it |
| `no entry` | the id names no entry, as `bilbo read` of it answers too | `read`'s sentence: `no entry <id>` or `no entry's id ends with <short id>` | correct the id |
| `several entries` | several entries end in the short id | `read`'s sentence: `<short id> names <n> entries: …; give the id of one`. It lists up to [`read.matches_listed`](configuration.md#keys) of them, five unless set, and says how many more there are | cite the id of one |
| `unread kind` | the entry is of a kind this bilbo cannot read | `read`'s sentence: `entry <id> is of the kind <kind>, which this bilbo cannot read` | cite an entry `bilbo read` prints |
| `not a locator` | the text after `#` does not parse as a locator, as a heading path does not | `read`'s sentence, then `; the quote is in <locator>` when it is found | cite that locator when the row gives one, else look for the records with `bilbo read` |
| `outside the entry` | the locator names a generation or records the entry lacks | `read`'s sentence, then `; the quote is in <locator>` when it is found | the same |
| `too short` | the quote has fewer words than [`cite.least_words`](configuration.md#keys), 6 unless set | `5 words; quote at least 6 words` | lengthen the quote |
| `ok` | the quote is in the cited records | the locator of the records it stands in | keep it |
| `elsewhere` | it is in the generation, and not whole inside the cited records | `the quote is in <locator>` | cite that locator |
| `not found` | it is not in the generation | `nearest: <locator> <words>`, or `the quote is not in the text` | copy it again from `bilbo read`, or drop the claim |

`nearest:` shows the first run of words, in the cited records or in the generation when no records are cited, that shares the most of the quote's words, each counted once. It is as long as the quote, or as that text when it is shorter, and is cut at `cite.hint_width` characters, 300 unless set.

### Output

Standard output, one row a citation in the draft's order, four fields apart by tabs: the line its `bilbo:` is on, the verdict, the ref as the draft has it, and the detail. A control character in a field is written as its escape. The last line counts the citations.

```text
1	ok	01JC5Q3V7XKM4P8R2T6W9YB0DG#r8-11	#r10
2	elsewhere	2T6W9YB0DG#r12-21	the quote is in #r10
[rows 3 to 6 are left out of this example]
checked 6, ok 1, elsewhere 1, failed 4
```

A person at a terminal gets a table and a summary. In the table the line is bold and right-aligned; on a row that is `ok` the detail is dim, and on every other row the verdict is yellow and the detail is not dim, since it says what to do. The summary takes `▲` when a row is not `ok` and `◇` otherwise. A draft with nothing to check prints no row and exits 1: stderr says `nothing to check: the draft is empty` of a draft that holds only white space, and of any other the lines of the citations with no quote, then `nothing to check: the draft holds no citation`. A draft that is not UTF-8 is refused, exit 1: `refused <path>: not UTF-8 (byte N)` for a file, N being the number of bytes before the first that is not UTF-8, and `refused the draft: it is not UTF-8` for standard input. Over a store that holds no entry, a detail that begins `no entry` ends `: nothing is kept yet`. A run that cannot open or read the store prints no row and no count: stderr has the store's notice when it waited, then the lines of the citations with no quote, then the failure's line, and the exit code is that failure's.

### Checking while bilbo writes

`cite` only reads: it creates and changes nothing in the store, the state or the cache folder. It opens the store as `read` does ([Reading while bilbo writes](#reading-while-bilbo-writes)) and lets its lock go before it looks for a quote.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | every citation is `ok` or `elsewhere` |
| 1 | a citation fails; the draft is empty, holds no citation, cannot be read or is not UTF-8; there is no store, it is written for longer than `store.wait`, or it could not be read |
| 2 | usage or config error, a call with no argument among them |

## tag

```text
bilbo tag
bilbo tag tag:<name>
bilbo tag <ref>... [--add <tag>]... [--remove <tag>]...
```

Lists the tags, lists the entries that carry one, or changes the tags of entries.

A tag is a label somebody declared for an entry: a person, an agent that passes it, or `bilbo derive` from a model's answer when you turn that on. bilbo reads no tag from what an entry holds. There is no list of allowed tags: a tag exists while an entry carries it.

### The tags

`bilbo tag` prints one row a tag, in name order, its fields apart by tabs: the tag as `--in` takes it, how many entries carry it, and how many of each kind.

```text
tag:carpentry-docs	40 entries	markdown 40
tag:garden	213 entries	markdown 4, session 209
tag:rust	117 entries	markdown 117
```

On a terminal each tag is one row of a table: the tag in bold, the number of entries and its noun, and the kinds dim. A change (`--add`, `--remove`) says `changed the tags of <n> entries` with `◆` (`nothing changed` with `◇`, `▲` when the close was refused or failed) and `<n> unchanged` under it. On an agent's terminal the rows are the tab-separated ones with their text escaped. With no tag in the store it prints nothing, says `no entry carries a tag` on stderr and exits 0. When the store itself says it holds no entry (no segment file holds a byte past its header), the line ends `: nothing is kept yet`, and so does `tag:<name> names no entry`; a store that holds entries leaves the suffix off and keeps the diagnostic.

### The entries of a tag

`bilbo tag tag:<name>` prints one row an entry that carries the tag, in id order, its fields apart by tabs: its id, its kind, its capture label, or `-` for an entry with none, and who declared the tag for it, `person` or `model`. A tab or a line feed in a capture label is written `\t` or `\n`, as `bilbo read` writes it, so a row is always four fields on one line. `bilbo read <id>` reads one. A tag no entry carries is `tag:<name> names no entry`, exit 1. On a terminal the rows are a table: the id in bold, the kind, the capture label or `-`, and `person` or `model` dim; on an agent's terminal they are the tab-separated rows with their text escaped.

### Changing tags

A `<ref>` is what `read` takes for an entry, with no `#` part: a tag is on an entry, not on records. Every ref is resolved, and every entry checked, before anything is written; an entry named by two refs is one entry. A ref gets the answer `read` gives it, in `read`'s words, and nothing is written: one that names no entry ends the run with exit 1; one that names several entries, or that does not parse, is a usage error, exit 2. Each entry then carries the tags it had, with those of `--add` and without those of `--remove`. Adding a tag an entry does not carry yet, when that would leave it with more than `tag.cap` tags, 32 unless set, ends the run with exit 1 and nothing written. A tag the entry already carries can always be made yours, whatever the number of its tags.

`--add` makes a tag yours, whoever declared it. `--remove` takes a tag off an entry and keeps its name with the entry: `bilbo derive` never declares a name you removed from an entry, until you declare it there again, with `--add` or with `bilbo remember --tag`. Removing a tag the entry does not carry changes nothing. `bilbo read` shows both, the tags and the removed names.

Standard output, one line: `changed <n>, unchanged <n>`. An entry is changed when anything of its tags was written, so an `--add` that makes a model's tag yours counts. A tag no entry carried before the run is said on stderr, `tag:<name> is new`: a typo makes a tag. Changing tags writes the store, so it waits for another bilbo that writes it, as `remember` does, and it closes as `remember` does: it serves a request another bilbo left for one more pass over the follows ([Two runs at once](#two-runs-at-once)), with `remember`'s lines on stderr, and seals when a seal is due. The change itself makes no index again: `recall --in tag:<name>` sees it at once.

`derive.in` and `derive.not_in` are read when a `derive` run plans. A tag you add or remove while a run is under way counts from the next run: to keep an entry from a provider, tag it before the run that would send it.

The store only grows: a tag that was removed is no longer the entry's, and the frame that held it stays in the store.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success, also when nothing changed and when the store has no tag |
| 1 | a ref that names no entry, a tag no entry carries, a new tag that would leave an entry with more than `tag.cap` tags, a store failure, or a pass over the follows run again for another bilbo failed, refused a file or could not ask `exclude` of an entry |
| 2 | usage or config error: refs with neither `--add` nor `--remove`, either of them with no ref, a name that is no tag, a tag both added and removed, a ref with a `#` part, a ref that does not parse, a session id or a short id that names several entries, `tag:<name>` beside another argument |

## forget

```text
bilbo forget <ref>...
```

Takes entries out of `recall`. A `<ref>` is what `read` takes for one entry, with no `#` part: of the ref a `recall` hit prints, give what comes before the `#`. Every ref is resolved before anything is written.

A ref that names no entry ends `: nothing is kept yet` when the store holds no entry, as for `read`; the exit code is 1 either way.

Nothing is taken out of the store. An entry the run forgot keeps its id, its tags and every generation it had, and its newest generation holds no record: `recall` gives no hit of it, and `bilbo read <id>#g<n>` still prints any earlier generation it had, for a kind `read` reads. A run that finishes its writes then brings the search index up to date, as `remember` does, and says so when it cannot. A bilbo from before `forget` does not know a forgotten entry and may undo a forget.

### The label

A forgotten entry gives up its capture label, which another entry can then hold, for `forgotten:<id>:<bytes>:<digest>:<label>`: its id, the size and digest of what it held, and a capture label, at first the one it gave up. A session's id no longer names the forgotten entry; its own id still does.

### What belongs to it

What belongs to an entry is forgotten with it: the entries that belong to it through an id label, at any depth (a session's subagents), and the notes and the summary `bilbo derive` wrote of it and of each of those. Each can also be forgotten on its own. `bilbo derive` writes nothing for a forgotten entry, and writes no notes or summary again that were forgotten while no entry holds the capture label they had. A pass forgets in the same way each entry a rule of `exclude` names ([What exclude leaves out](#what-exclude-leaves-out)).

### A forgotten file

The entry's file is left where it is. bilbo takes a file for a forgotten entry's only when no entry holds the file's own path and the file is of that entry's kind. When it reads the file, it goes by the `id` the file carries or, when no entry holds an `id` of the file's, by its path and the bytes it begins with. So a file with no `id` that was renamed, or whose beginning was edited, can be kept again, as a new entry.

A pass over the follows, and `bilbo remember <folder>`, pass such a file over: nothing of it is kept, and it counts in `unchanged`. A run that read the file and ends without a store failure says `passed over <path>: its entry <id> was forgotten`, and adds `; bilbo remember <path> keeps it again`, the path written for a shell, unless the path holds a character a line would not show as it is.

`bilbo remember <file>`, with such a file itself as its target, is the way back. Unless the file is refused or the store fails, the entry has the file's capture label again and the file is kept into it as any kept entry's file is; a label `derive:<id>` or `summary:<id>` that a forgotten entry had and no entry holds goes back to such an entry, as it is, and `bilbo derive` judges the entry as any other; and a run that ends without a store failure says `kept <path> again: its entry <id> was forgotten`.

### Output

Standard output, one line: `forgotten <n>, belonging <n>, unchanged <n>`: the entries named that this run forgot, those it forgot because they belong to an entry named, and the entries named that were forgotten already. On a terminal it is a summary: `forgot <n> entries` (`forgot what was left of <n> entries` when only what belonged was forgotten, `nothing new to forget` for none), `◆` for a change, `◇` for none and `▲` when the close was refused or failed, with `<n> belonging, <n> unchanged` under it, zeros left out. A run that ends without a store failure also says a line on stderr for each entry it forgot, beginning `forgot <id>`, with the label it had.

When the store fails while the run writes, the run exits 1 with no counts and no `forgot` line, and says, before the error, `stopped part way: bilbo forget <id>... finishes it`, with the id of each entry named. Run that command once the cause is gone, not the one you typed.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success, also when every entry named was forgotten already |
| 1 | refused or failed, as for a ref that names no entry |
| 2 | usage or config error, as for a ref that names several entries |

## reindex

```text
bilbo reindex
```

Makes the catalog and the search index again from the store. Both live in the cache folder ([Configuration](configuration.md#folders)) and hold nothing the store does not, so `reindex` loses nothing: run it after the cache folder was deleted or restored from a copy, after `search.chunk_tokens`, `search.chunk_overlap`, `markdown.heading_width`, `conversation.name_width` or `conversation.quote_width` changed, or when an index is in doubt.

### What it makes

- **The catalog**, `catalog.sqlite`: rebuilt from every segment and `open.seg`, as a `bilbo remember` rebuilds a missing one.
- **The label tables**, in `catalog.sqlite`: the text labels of every entry the run read and indexed (its capture label and, for a session, the folder labels its reader gives, or for a conversation its name and its source), and their words, which `recall --in` matches. Only an index run files them: a catalog made again holds none until the next `remember`, `refresh`, `forget` or `reindex`, and nothing takes a row from an entry the committed index still holds. The capture label and the id label are in the store's own meta and survive any rebuild.
- **The index**, the folder `index/`: one document for each chunk of each entry's newest generation. A chunk is consecutive records packed up to `search.chunk_tokens` tokens of the Qwen3-Embedding tokenizer; a record longer than that is cut into chunks that share `search.chunk_overlap` tokens. A record that renders to more than 1 MiB is cut at line ends before it is counted. The index holds each chunk's words (lowercased, without 33 English stopwords, stemmed) and where each stands in the chunk, and where its records are in the store (entry, generation, record range, date, kind), its length and the digest of its text, never its text. A word of more than 4,096 bytes is not indexed.

An entry whose kind no reader reads is left out and counted as unread. Older generations of an entry are not indexed; `bilbo read` still prints them.

`reindex` replaces only its own files: `catalog.sqlite` with its journals, and the files of an index it made. The `index/` folder holds a file `bilbo-index` that marks it as bilbo's. An `index/` folder that holds anything and lacks that file, that holds a stranger beside it, or that is a link is refused, exit 1, and nothing in it is touched: move it away or set `paths.cache` to another folder. The old index stays in place until the new one is whole, so while `reindex` runs the folder holds both.

### An empty store

When the store, asked while the run holds it, holds no entry (no segment file holds a byte past its header, and the run's own open made none), the line a person reads says `nothing to index: nothing is kept yet`, as long as the run indexed no entry, the follows run again at its close kept none, and the close was neither refused nor failed. The two lines a pipe gets do not change. A store whose entries are of a kind the index leaves out is not empty and says `nothing to index`.

### What it keeps

The catalog remembers the size and time of each file `remember` kept, so a later run skips a file that has neither changed. `reindex` carries those over from the old catalog. When the old catalog is missing, unreadable or another store's, they are lost, and the first `bilbo refresh` after it reads every followed file once more to find that nothing changed.

### While another bilbo runs

`reindex` holds the store's lock from start to end, as a `bilbo remember` of a file, a folder or a note does, and waits for one that is writing, saying so on stderr. A `bilbo remember` that keeps something waits for `reindex`; a look opens no store and waits for nothing, and a keep of a page fetches first and waits only from then to its close. A `bilbo refresh` that finds `reindex` running exits 0 and asks for one more pass, as it asks any writer ([Two runs at once](#two-runs-at-once)). `reindex` closes as `remember` does: once it has committed the index it serves that request by running the follows, grows the index from the cursor it committed after each pass, and seals when a seal is due. Its lines for a pass are `remember`'s, on stderr; stdout counts only its own rebuild; the exit code is 1 also when a pass failed or refused a file. A `reindex` whose own rebuild fails releases the store as it is: it runs no close loop, does not seal and leaves another bilbo's request for the next writer. Only a failure inside its close loop follows `remember`'s rule that the run tries the index no more.

### When it is needed

`remember` and `refresh` keep the index current, so `reindex` is for an index in doubt, and after a store is restored from a copy, always: bilbo cannot tell an older or branched history that kept its catalog id from a current one. An index kept that way ranks as a rebuilt one, scores included. An index of an older format is made again by the next `remember`, `refresh`, `forget` or `reindex`: this bilbo folds accents, keeps where each word stands and indexes the folder labels each session reader supplies, so the first one after an upgrade makes the catalog, the labels and the index again, once. A failed entry is tried again by the next two runs of `remember`, `refresh` or `forget`, then waits for a change or a `reindex`.

### Output

Standard output, two lines:

```text
entries <n>, chunks <n>, unread <n>, failed <n>
index bytes <n>, milliseconds <n>
```

`entries` are the entries indexed, `unread` the ones left out for their kind, `failed` the ones left out whole because their records could not be read back, a reader or the tokenizer failed on them, or the tokenizer could not split a text of them; each kind left out and each failed entry gets a line on stderr, and any failed entry makes the exit code 1. `index bytes` is the size of the index's files, `milliseconds` how long the run took. On a terminal the same counts come as a summary: `indexed <n> entries` (`nothing to index` for none, and `nothing to index: nothing is kept yet` only when the store, asked while the run held it, holds no entry, the run indexed none, the follows run again at its close kept none and the close was neither refused nor failed: [An empty store](#an-empty-store)), `▲` when an entry failed or the close was refused or failed, `◆` for entries indexed, `○` for none; then `<n> chunks, <n> unread, <n> failed` with zeros left out, and `<size> index in <span>`, for example `3.2 MiB index in 48s`. It shows `rebuilding the catalog` and `indexing: <n> chunks` as progress. An entry that holds summaries ([Summaries](#summaries)) is of a kind bilbo keeps with no reader, `summary`: every index run passes over it, and it counts in none of the four and has no line.

A store that cannot be read, or a damaged frame found while the catalog is rebuilt, stops `reindex` with the store's error and exit 1 before the index is touched.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success, also when entries of a kind no reader reads were left out |
| 1 | an entry could not be read back, the `index/` folder is not bilbo's, or the store or the index could not be read or written |
| 2 | usage or config error, a store root that holds bilbo 0.20's `notes/` or `library/`, or a state or cache folder inside the root |

## derive

```text
bilbo derive [--dry-run] [--redo] [--calls <n>] [<entry>...]
```

Writes notes about entries that stopped growing, with a model you configure, and keeps them as entries of their own. With no `<entry>` it takes every due entry that `derive.in` names or whose kind `derive.all` names; with some it takes those alone. An `<entry>` is an id, the end of an id or a session's id, as `bilbo read` takes one, with no records after it: the page has no room for that. A ref that names records, `#r3-9` or `#g1`, is a usage error.

Whatever the kind and whatever the instruction, what derive writes is notes: paragraphs that each point at a range of records of the entry they were written from. An instruction changes what the paragraphs say, not what they are. A run also writes a summary of each entry: one short paragraph about the whole entry, which `bilbo digest` shows on the entry's row ([Summaries](#summaries)).

### Turning it on

`bilbo setup` asks for these at a terminal ([The screens](#the-screens)): a yes there adds `session` to `derive.all` when its save carries the model's answers. By hand: to let bilbo send text, set `derive.enabled` to true and choose a provider with `llm.provider`. Choose what it may send with `derive.all`, `derive.in`, or both. Anything you name in `derive.not_in` stays out. No bilbo verb but `derive` sends anything, and `derive` sends nothing while `derive.enabled` is false, `llm.provider` is empty, or `derive.all` and `derive.in` are both empty. For a provider reached by its API:

```sh
bilbo config set llm.provider anthropic
bilbo config set llm.anthropic.model claude-haiku-5-5
bilbo config set derive.all '["session"]'
bilbo derive --dry-run
bilbo config set derive.enabled true
```

`derive.all` takes kinds' names: `["session"]` names every session bilbo keeps, as a yes at `bilbo setup` does. `derive.in` takes what `recall --in` takes, `bilbo config set derive.in '["<a word of a label, or an id>"]'`, and names those entries. A kind in `derive.all` that no reader reads, or `note`, the kind of the notes derive writes, is a config error: `derive.all: no reader reads the kind '<kind>'; the kinds are <the kinds>`, or `derive.all: 'note' is the kind of the notes derive writes; the kinds are <the kinds>`.

**A conversation is sent only when `derive.all` names its kind,** as in `["session", "conversation"]`, because other people wrote it. Neither a value of `derive.in` nor an entry or a tag on the command line sends one: the dry run says `left out: not named by derive.all`. `derive.not_in` still wins. With the kind named, its summaries are written. Its notes, and the tags a model picks from them, also need an instruction of yours in `derive.instructions.conversation`, since bilbo ships none for this kind. A session can still hold what an agent read of a conversation, and that text goes where the session goes.

`llm.anthropic.model` defaults to `claude-sonnet-5-5` and `llm.openai.model` to `gpt-6.1-sol`: the second line of the block names another.

For the words of a label, `derive.in` and `derive.not_in` follow the rules of `recall --in`: both reach a session by its folder labels and by the words of its capture label, as they reach any entry. An AGY conversation has no folder label, so a project folder in `derive.not_in` does not keep that project's AGY conversations from a provider: a tag does, and so do the words of the transcript's path (`brain` reaches every AGY conversation).

`derive.in` and `derive.all` also name the entries a summary may be written of, of every kind: with the instructions bilbo ships, a Markdown file that `derive.in` names, or every Markdown file while `derive.all` holds `markdown`, can be sent for its summary though no note is written of it ([Summaries](#summaries) says when). A kind you give an instruction in `derive.instructions` gets notes, and its summary is then written of them. A word that names sessions by their folder names the files kept from that folder too. The dry run's `summaries:` line counts what is due before anything is sent, and `derive.summary.enabled = false` asks for none.

Run `--dry-run` before `derive.enabled`: it says what a run would send, and sends nothing, whether derive is on or not. The providers are `anthropic` and `openai`. A provider is reached by the way its `via` names: `api`, a request with a key, unless you set another. `bilbo config set llm.anthropic.via tool` takes Anthropic's tool, `claude`, with its own login, and `bilbo config set llm.openai.via tool` OpenAI's, `codex`, with a login of its own in a folder of bilbo's. The dry run's `provider:` line says the way.

### Providers

A provider is who makes the models, and `llm.<provider>.via` is the way bilbo reaches them: `api` sends a request to the provider's API with a key, `tool` starts the provider's tool with its own login. Both providers take both. The provider's table, `[llm.anthropic]` or `[llm.openai]`, holds `model` and `via`. `model` has a default, and both ways read it. Each way has a table of its own under it, and only the one `via` names is used; a value in the other is still checked. Each key is in the [configuration page](configuration.md#keys).

By `api` a provider needs a `model` and a key. `[llm.anthropic.api]` holds `endpoint`, `version`, `key_env`, `key_command`, `headers` and `extra`; `[llm.openai.api]` holds the same without `version`. `extra` adds fields to the body of every request, and `headers` adds headers:

```toml
[llm.anthropic]
model = "claude-haiku-5-5"

[llm.anthropic.api]
extra = { output_config = { effort = "low" } }
```

```toml
# Refusals of a safeguard answered by another model, on the provider's side.
# The header and the field are the provider's; bilbo turns nothing of it on.
[llm.anthropic]
model = "claude-haiku-5-5"

[llm.anthropic.api]
headers = { anthropic-beta = "server-side-fallback-2026-07-01" }
extra = { fallbacks = "default" }
```

bilbo refuses a field of `extra` that it writes itself, that offers the model a tool or that makes the provider keep the records, and a header that it writes itself. `extra` may ask the provider to cache the prompt.

With the second the model that answered can differ from the one named; the log has both. `derive.answer_tokens` counts the model's thinking, and a low value is spent on thinking first: an answer cut there holds no note.

By `tool`, `anthropic` is the tool claude, with its own login and no key: `[llm.anthropic.tool]` holds `program`, `effort`, `arguments`, `inherit`, `environment` and `project_files`. bilbo runs the tool with no tool the model can call, and does not start it otherwise: `llm.anthropic.tool.arguments` is read as flags bilbo knows, each with its values: `-p`, `--model`, `--effort`, `--output-format`, `--tools`, `--disable-slash-commands`, `--strict-mcp-config`, `--setting-sources`, `--settings`, `--no-session-persistence`, `--safe-mode`, `--system-prompt`, `--append-system-prompt`, `--fallback-model` and `--max-budget-usd`. Any other item is refused, and so is a flag written with `=`. The list must hold `--tools` followed by `""`, `--strict-mcp-config` and `--safe-mode`, and `{instruction}` only as the value of `--system-prompt` or `--append-system-prompt`. A flag of a later version of the tool waits for bilbo to know it. Two things no argument rules: what `llm.anthropic.tool.environment` or a settings value makes the tool do, and the hooks of the machine's managed settings, which the tool runs with the prompt whatever its arguments are. A reply that shows a tool was reached is a failed call: more than one turn, a denied permission, or a count above 0 of a server tool or of a subagent. A reply without one of the fields bilbo reads for that is a failed call too, and charges nothing: bilbo reads the reply as claude 2.1.327 prints it, and the run names the field. The list must also hold `--no-session-persistence`: without it the tool would save every call as a session under `~/.claude/projects`, which `bilbo refresh` follows by default.

The tool runs in an empty folder of bilbo's state folder, `<state>/derive/work`, or `work-1` to `work-<n>` beside it while `derive.at_once` is over 1, with only the variables `llm.anthropic.tool.inherit` names: its own login is found through `HOME`, and nothing of the caller's session reaches it. bilbo does not start it when a folder above that one holds a file the tool reads as a project's (`llm.anthropic.tool.project_files`): set `paths.state` outside any project. An empty file there says nothing to the tool and does not count: Claude Code's sandbox leaves such files in a folder it may write. `DISABLE_PROMPT_CACHING` is set because the tool would otherwise pay to cache a prompt it never sends twice. bilbo stops the tool at `llm.timeout`, with what it started in its process group; a process that starts a session of its own is not stopped. A tool may make more than one request of its own for one call; with no tool on offer it makes one. A timer's run has no shell environment: its `PATH` is the one `bilbo setup` wrote into the unit, which holds the folder setup found the tool in. Give `llm.anthropic.tool.program` its full path when the program is in none of them.

By `tool`, `openai` is the tool codex, release 0.169.0, on a ChatGPT login of its own and no key: `[llm.openai.tool]` holds `program`, `effort`, `arguments`, `inherit`, `environment`, `home` and `system_files`. It is for a personal ChatGPT plan. bilbo runs the tool with no tool the model can call, and does not start it otherwise. bilbo finds the program once a run, asks it its release then and again before every call, and stops at any other than 0.169.0: its arguments, and its reading of what the tool prints, are that release's, and a later one waits for bilbo. It starts the program by the path it found it at, for every call, and stops the run if that path leads to another file meanwhile. bilbo writes the model's entry of the tool's own catalog, as `codex debug models --bundled` prints it, with its tools turned off: `llm.openai.model` must be a model that release bundles, and `llm.openai.tool.effort` an effort that entry lists. `llm.openai.tool.arguments` is read as flags, settings and features bilbo knows: `exec` first and `-` last; the flags `--json`, `--ephemeral`, `--ignore-user-config`, `--ignore-rules`, `--skip-git-repo-check`, `--strict-config`, `-s`, `-m`, `-c` and `--disable`; a setting of `-c` or a feature of `--disable` that is not in the default list is refused, but for `model_verbosity`, `model_reasoning_summary` and `service_tier`, which `-c` may add. The list must keep every item of the default that removes a tool or your own setup, with `-m` followed by `{model}` and the effort as `{effort}`, and the run names the one that is missing. A reply that shows a tool was reached ends the run, and charges no entry a try.

The tool gets a home of bilbo's own, `<state>/derive/codex` unless `llm.openai.tool.home` names another, so nothing of your codex setup reaches a request. bilbo never makes it and never opens its login. Make it and log in once:

```sh
mkdir -p -m 700 ~/.local/state/bilbo/derive/codex
CODEX_HOME=~/.local/state/bilbo/derive/codex codex login
```

Give `CODEX_HOME` to that one command and do not export it. `bilbo derive --dry-run` prints the folder in force as `home:`. Use it for nothing else. bilbo does not start the tool when the folder holds a file codex reads as your setup (`AGENTS.md`, `AGENTS.override.md`, `config.toml`, `.env`, `environments.toml`, `rules`, `skills`, `hooks.json`, `agents`, `memories`); when it is your own codex home or the folder the tool runs in, or holds one, or is inside one; when its group or others can write to it; or when its `auth.json` is missing, a link, or a file with a second name.

The tool runs in the folders claude runs in, `<state>/derive/work` or `work-1` to `work-<n>`, with only the variables `llm.openai.tool.inherit` names, the ones `llm.openai.tool.environment` gives, and two bilbo sets: `CODEX_HOME`, and `HOME`, which is the empty folder the call runs in, so the tool finds nothing of yours through it. A git checkout around that folder adds nothing: the arguments must hold `-c project_root_markers=[]`, with which codex takes the folder it runs in as the project's root and reads no skill of a checkout above it. bilbo itself needs `HOME` or `CODEX_HOME` in its own environment, to tell your codex home from its own. It does not start the tool while your own codex home is a folder the tool runs in, or is inside one: bilbo empties that folder before each call. Neither list takes `HOME` or a variable whose name starts with `CODEX_` or `OPENAI_`: such a variable can give the tool another login or another place to send a request. A machine that reaches the network through a proxy adds `HTTPS_PROXY` to `inherit`. `derive.answer_tokens` is not sent, since the tool has no setting for it: an answer the service cuts is a failed call, and the run says to lower `derive.window`. The log names the model that answered only when the service sent the request to another. A spent plan or a lost login stops the run, and so does an error of the tool's that bilbo does not know: it charges no entry a try. A timer's run has no shell environment: its `PATH` is the one `bilbo setup` wrote into the unit, which holds the folder setup found the tool in. Give `llm.openai.tool.program` its full path when the program is in none of them.

Three things no argument rules. A file of the machine that configures codex whatever its arguments are: bilbo does not start the tool while one of `llm.openai.tool.system_files` exists (`/etc/codex/config.toml`, `/etc/codex/managed_config.toml`, `/etc/codex/requirements.toml`, the machine's skills in `/etc/codex/skills`, and on macOS the managed preferences of the machine or of one of its users, where Apple documents them); read the file, then take it out of the list to run with it. A file or a folder there that bilbo cannot read stops the run too. A forced preference macOS keeps anywhere else is not seen. A configuration bilbo cannot see: the one a business, education or enterprise workspace of ChatGPT gives its members from the service, which is why this way is for a personal plan. And what codex adds on the account's word: while the account's Codex setting for commit attribution is on (the service reports it to the tool as `commit_attribution_enabled`), every request carries codex's instructions for commits and pull requests beside bilbo's. bilbo can neither remove nor see them, and the model has no tool to act on them; turn the setting off in the account to keep them out.

### The key

An API key is never a value of the config file: `bilbo config` prints every value. Name the variable that holds it with `key_env`, or a program that prints it with `key_command`, both in the provider's `api` table; the program's output is in no message. The program is your own: it gets bilbo's environment as it is and runs in bilbo's state folder, within `llm.timeout`. An endpoint is printed by `bilbo config` and in errors like any value, so no key belongs in it. When a run has read the key, a setting that goes into the request and holds it (`model`, or `version`, `headers` or `extra` of the `api` table) stops the run before anything is sent, and the message names the setting, never its value; the endpoint is the exception, which the guard does not read, so no key belongs in it.

A timer's run has no shell environment, so a variable your shell sets is not there. Give the key through `key_command`, with the program's full path. `bilbo setup` keeps a key you type there in the keychain, the keyring or a private file, and writes the command that prints it ([The API key](#the-api-key)). With systemd the unit can instead name a file of your own with `EnvironmentFile=`. Make that file private before the key goes into it:

```sh
install -m 600 /dev/null <the file>
```

Then write one line in it with an editor, the variable `key_env` names, `=`, and the key (`ANTHROPIC_API_KEY=<the key>` with the default), and add `EnvironmentFile=<the file>` in a drop-in of the unit (`systemctl --user edit bilbo-derive.service`): `bilbo setup` writes the unit's own file again and never reads a drop-in. Never write the key into the unit's file or the agent's plist. A launchd agent can name no such file, so on macOS `key_command` is the one private way: a program that reads the key from your keychain, as the command `bilbo setup` writes where it finds `security`, or from a private file.

### Where a request goes

An `https` endpoint follows the proxy the environment names, as other programs do; the tunnel keeps the request encrypted to the provider. A plain `http` endpoint is taken only at `127.0.0.1` or `[::1]`, written as an address and not as `localhost`, and is reached with no proxy: the key is in the request. No redirect is followed.

### What is due

Each entry is in one state, the first that holds: its labels are not current (the index failed on it, or on the entry it belongs to); it is a conversation and `derive.all` does not name that kind; its kind has no instruction; it belongs to another entry, as a subagent's session does; neither `derive.in` names it nor `derive.all` its kind; `derive.not_in` names it; it is still growing; [`exclude`](#what-exclude-leaves-out) names it or cannot judge it; it is covered; it is passed over; or it is due. An entry is still growing until its newest records were sealed `derive.quiet` ago, so a note appears one to two hours after an entry's last record with the defaults; naming the entry skips that test and no other. An entry is covered when the runs of its newest notes cover every record, whichever instruction, provider or model wrote them: only `--redo` compares those with the ones in force. An entry whose kind's reader cannot promise that new records leave earlier text as it was (Markdown) is derived again from its first record each time it grows: an instruction added for such a kind costs a full pass at every change of the file. `derive.in` and `derive.not_in` are read when a `derive` run plans. A tag you add or remove while a run is under way counts from the next run: to keep an entry from a provider, tag it before the run that would send it. A summary is judged apart from the notes: an entry whose kind has no instruction is left out of note writing and can still be due for its summary ([Summaries](#summaries)). Nothing is planned for a forgotten entry, nor notes for an entry whose notes were forgotten while no entry holds their label ([What belongs to it](#what-belongs-to-it)).

### A call

An entry's uncovered records are cut into windows of at most `derive.window` tokens, of whole passages; a passage over `derive.passage` tokens is sent as its start and its end. `derive.window` counts the records' text alone: the request is that plus the instruction and up to `derive.earlier` tokens of the entry's newest earlier notes. Windows are called in order, and a window is called only when every record before it is covered. `derive.calls` counts requests sent to an API and runs of a tool's program, retries included. At a replay, an answer whose entry is at another generation than the one it was asked about is dropped, with a line, and so is an answer for an entry that `exclude` now names. A ref on the command line that `exclude` names says `<ref> is left out by exclude`, or `<ref> is not sent: exclude cannot be asked, since its file is gone or cannot be read`, and the dry run's `entry` line says `left out: exclude`.

### Several calls at once

A run has up to `derive.at_once` calls out at once, 4 unless you set it, each for another entry. An entry's own calls still go one after another: each window is sent up to `derive.earlier` tokens of the entry's newest notes, those of the windows before it among them; its tags are asked about its notes; and its summary is asked about its notes or, where bilbo has no instruction for the entry's kind, about the entry's own text ([Summaries](#summaries)). A run has a width: it starts a call only while fewer calls than that are out. The width is `derive.at_once_start` at first, 1 unless you set it, and never more than `derive.at_once`. An answer adds `derive.at_once_step` to it, 1 unless you set it. A call that comes back busy, or with no answer within `llm.timeout`, puts it back to `derive.at_once_start`, and after that only an answer to a call sent later adds to it. `derive.at_once = 1` sends every call after the one before it.

In a run where no call fails or is asked again, and every model it needs is made ready and is bound, the entries a run takes up and the requests it sends are the same whatever `derive.at_once` is; the counts of `--dry-run` are the same in every case: when a run takes an entry up, the calls the entry still plans are set aside for it out of `derive.calls`, no later entry can take them, and no later entry is taken up while one ahead is short of calls. A call's line in the log and its block in `spool/` are written when its answer comes back, so those of different entries come in the order the answers came. A line with no call behind it, for a window passed over or a summary retired, is written when its entry comes to that window or to its summary, which can be after its earlier windows were answered. One entry's own lines keep their order. The lines on stderr are printed when the calls are over: one for each refusal, failure and pass, in the order they happened, and after them the line that says why the run ended, when it has one, also when a failure that came back later stands above it. A run that ends before its entries are done, at `derive.calls`, for failed calls in a row, for a busy provider or because the provider or the settings stopped it, can leave part way the entries it was working on then: up to `derive.at_once` of them, where a run at `derive.at_once = 1` leaves one. An entry whose window was refused or failed stays where it stood, at any `derive.at_once` ([When a call does not give notes](#when-a-call-does-not-give-notes)). Each waits for the next run, as any entry a run did not finish.

A call that comes back busy, or with no answer within `llm.timeout`, and is asked again holds every call back, not only itself: nothing is sent before its wait is over. With `derive.at_once` over 1, a busy call is not asked again when every call `derive.calls` has left is set aside for another entry: its entry waits for the next run, as when the calls run out, no entry is taken up after it in that run, and it still holds the other calls back for its wait. `derive.failures` failed calls in a row are counted in the order their answers came back, and the run ends for them only once no call still out to that model could break the row; it sends nothing while it waits. When a run's end is decided, for failed calls in a row, for a busy provider, or because the provider or the settings stopped it, the calls already out are waited for, each for as long as one call may take: an answer that comes is kept in `spool/` as any other, and the replay that ends the run writes it or drops it by the rules it has for every block; a refusal, and a failure that is the window's own, are charged at once as at any time; any other failure is logged; nothing is asked again. No answer that comes then charges a failure that waits: such a run leaves them uncharged at any `derive.at_once`. A run whose calls run out at `derive.calls` takes the answers of the calls still out as any other, and they charge what waits.

Each call a tool makes beside another runs in a folder of its own. With the tool codex, more than one call at once on one login was not measured: set `derive.at_once = 1` if a run's calls fail there. A run that is killed, by a Ctrl-C too, leaves the calls that were out unanswered, up to `derive.at_once` of them, each for a window, for the tags or for the summary of its entry: no answer of theirs is kept, and what they asked for stays due. A tool's program started for one of them is not stopped: it runs in a process group of its own, which the Ctrl-C does not reach, and no bilbo is left to stop it at `llm.timeout`, so it can still send its request.

### When a call does not give notes

What bilbo does with a call that gave no note depends on whose the failure is.

- **Refused:** the provider declined. The window is charged at once, its entry waits for the next run, and the run goes on.
- **The window's own:** the answer held no note bilbo can keep, reached a tool, or held the key. The window is charged at once, its entry waits for the next run, and the run goes on. With the tool codex a reached tool is not the window's: it ends the run and charges nothing.
- **The provider's or the settings':** the provider is busy, limits the rate, had an error of its own or could not be reached; or the key, the credit, a permission, the model or the address is wrong; or the connection could not be made secure; or its program could not be started. A busy provider is asked again, up to `derive.retries` times, after the wait it named or `derive.retry_wait`, multiplied by `derive.retry_factor` at each retry after the first; a wait over `derive.retry_limit` ends the run. Otherwise the run ends at once. Nothing is charged. With the tool claude, four statuses are read from a reply that says the API gave the tool an error, when bilbo can read that reply, it shows no tool was reached, it is no refusal and the tool exited with a code: a limit (429) and an overloaded API (529) are a busy provider, and a login the API does not take (401) or a request it does not allow (403) ends the run. A reply with another status, or with none, is the tool's error, which is either's. A 429 read this way is taken for a limit: the tool's reply does not say when it is a spend limit.
- **Either's:** no answer within `llm.timeout` after the retries, a request the provider rejected, an answer bilbo cannot read or one over `llm.response`, an answer that was cut or ended for a reason bilbo does not take, a tool's error. The entry waits for the next run and the run goes on. The window is charged once another call of the same run to the same model is answered before the run's end is decided, which shows that model was working: when `derive.tags.model` names a different model, an answer of the model that tags proves nothing of the one that writes the notes, nor the other way round. `derive.failures` such calls to one model in a row, with no answer of that model between them, end the run. With more than one call out, see [Several calls at once](#several-calls-at-once) for what in a row means. In a run that ends by itself or at `derive.calls`, any answered call to that model is the proof, so a setting that fails only the longest windows passes them over, and `--redo` takes them again once the setting is mended. A setting that makes every call give a cut answer or an unknown stop reason charges nothing, and costs a run at most `derive.failures` calls and the calls that were out beside them. With `derive.calls` no larger than `derive.retries` plus one, a window that is always busy or slow is called at every run and never passed over: the calls end the run before its retries do, and nothing is charged. With the tool codex an answer bilbo cannot read and an error of the tool's that bilbo does not know are not either's: each ends the run and charges nothing.

A run with a failed call exits 1. The newest entry comes first. A run that made a call and neither answered nor charged begins the next run one entry further, so no entry that fails keeps the others from their call. A run that ends by itself or at `derive.calls` charges the failures that still wait for each model that answered in it, and for no other; a run the provider ended leaves them all uncharged. A run that is killed between an answer and the charges that answer proves loses those charges, never the answer: the windows are called once more and charged at the next proof. A pass's record names no model.

A window charged `derive.tries` times is passed over: a run record says so, with no call, and the entry goes on. A request the provider rejects is said with its status, the provider's own error identifiers and the request's id, never with the provider's sentence: an error can hold text of the entry.

### Tags

With `derive.tags.enabled`, a run also files each entry it has written notes for under tags, with one more call an entry. It is off unless you turn it on, and the keys of "Turning it on" still decide whether anything is sent at all.

```sh
bilbo config set derive.tags.pick '["bilbo", "garden"]'
bilbo config set derive.tags.enabled true
```

The model picks from `derive.tags.pick` and from nothing else: a name it writes that is not on the list is dropped, and with an empty list no call is made. A name on the list need not be a tag any entry carries yet. The call is sent the entry's notes, the newest that fit `derive.tags.notes` tokens and the newest one whatever its size, and the list. bilbo adds nothing of the entry to them, no id, no path and no label, and never sends the entry's records here; the notes hold whatever names and paths they noted. The call goes to the provider and by the way `[llm]` names, to the model `derive.tags.model` names, else to the one that writes the notes. An answer gives an entry at most `derive.tags.most` tags, and none that would leave it with more than `tag.cap`.

The call's instruction is one bilbo ships. `derive.tags.instruction` names a file whose text is sent in its place, as `derive.instructions` does for a kind's notes. An instruction changes which tags are picked, not what an answer is: the file's text has to ask for the answer bilbo reads, each tag on a line of its own, exactly as it stands in the list, or the one line `(none)` when no tag fits. Whatever the file says, a name that is not on the list is never declared. What follows the instruction does not change: the notes inside `<notes>`, the list inside `<tags>`, one name a line, and a last line that asks for the tags. The file is read only while the tags are on and the list holds a name. A run that the keys of "Turning it on" stop does not read it; a dry run is not stopped by them. When it is read and is missing, empty or not UTF-8, the run ends with a config error, exit 2. Another text is another instruction. By itself it asks no settled entry again, one that has an answer about every name of the list and no note since: `--redo` makes every entry whose last answer another instruction gave due again. A call for tags that a run reaches is made under the text in force, for an entry due for a new note or a name it has no answer about, and for one whose asking was passed over under another text: that pass was of another asking.

An entry's tags are asked for once its notes cover every record, and again when a note is added to it or a name it has no answer about joins the list. They are declared as `bilbo tag <entry> --add` declares them, and `bilbo read` and `bilbo tag` show them as a model's. A tag you declared is never taken away, and a name you removed from an entry is never declared for it again. `--redo` asks again for an entry whose tags were picked under another instruction, provider or model, or were passed over, and takes back the model's tags that the new answer does not pick.

A call for tags that is refused or fails is treated as a window's: after `derive.tries` charges that asking is passed over. The notes written before it are kept. By the tool `claude`, `llm.anthropic.tool.arguments` must give `--model` the value `{model}`, hold no `--fallback-model`, and give a system prompt no other value than `{instruction}`; the default does. A list that does not ends the run before its first call for tags, with the notes kept. A run whose calls end before that call is not stopped for it.

Only an entry `derive` wrote notes for gets a tag this way. An entry neither `derive.in` nor `derive.all` names, one `derive.not_in` names, one still growing that you did not name on the command line, and one whose kind has no instruction get none. So `--in tag:<name>` names the part of the store that was tagged and says nothing of the rest: add the words or the id that name the rest. A session's notes come with it, as do the subagents linked to it by an id label. A `derive.in` that names nothing but a tag the model itself declares, beside an empty `derive.all`, sends nothing while no entry carries that tag: the model only tags what `derive.in` or `derive.all` already names.

bilbo keeps what each entry was answered in a file of its state folder, `derive/tagged`. On another machine, or if that file alone is lost, each entry is asked once more. An ordinary run takes no tag away by it: the new answer can only give the entry a tag of the model's that it did not carry. A run with `--redo` asks each such entry again as well and, as `--redo` does, takes back the model's tags the new answer does not pick. Either way a tag you declared stays, and a name you removed does not come back. The state folder also holds what the store has not sealed yet: losing the whole folder can lose your latest changes of tags with it, as it loses any capture not yet sealed.

Turned off again, a run asks for no tag. The tags already declared stay and still count, for `--in` and for `derive.in` alike, and an answer an earlier run had already been given is still kept.

### Summaries

With `derive.summary.enabled`, which is on unless you turn it off, a run also writes a summary of each entry it may send: one paragraph that says what the entry is about and what it holds, in the one or two sentences the instruction bilbo ships asks for, for a reader who sees it on a row of [`bilbo digest`](#digest) and decides whether to open the entry. The keys of "Turning it on" still decide whether anything is sent at all.

A summary is written of an entry that `derive.in` names, or whose kind `derive.all` names, and `derive.not_in` does not, once it stopped growing, whatever its kind; naming the entry on the command line skips that wait and no other test. A forgotten entry gets none, and neither does an entry whose summary was forgotten while no entry holds `summary:<id>`. An entry that belongs to another, as a subagent's session or the notes of a session do, gets none. Where bilbo has an instruction for the entry's kind, the summary is written of the entry's notes, once note writing has nothing left to write of the entry, and the call is sent those notes. Where it has none, as for a Markdown file or a note kept with [`bilbo remember -`](#a-note-with-no-file), it is written of the entry's own text, and the call is sent that text. bilbo adds nothing of the entry to either, no id, no path and no label. What is sent of an entry is cut to `derive.summary.window` tokens: its start and its end, shared by `derive.passage_head`, around a line `[cut: <n> tokens]`. An entry whose notes or text are fewer than `derive.summary.least` tokens gets no first summary: it is short enough to read as it is. The call goes to the provider and by the way `[llm]` names, to the model that writes the notes: one call an entry, after the entry's notes and its tags.

An `<entry>` you name whose kind has no instruction is taken for its summary, by the same rules: one that neither `derive.in` nor `derive.all` names is refused as any other ref is. The run writes the summary when it is due, says nothing of it when it is written, and exits 0. With `derive.summary.enabled = false` such a ref is refused, since its kind has no instruction, and the run exits 1.

The call's instruction is one bilbo ships, the same for every kind. `derive.summary.instruction` names a file whose text is sent in its place; the text has to ask for the answer bilbo reads, one paragraph of plain text. What follows the instruction does not change: the notes inside `<notes>` or the text inside `<entry>`, and a last line that asks for the summary in at most `derive.summary.most` characters. A longer answer is kept whole. An answer is not kept when it is empty, when it is more than one paragraph, when the share of its names that stand in what was sent is under `derive.names`, or when it is one string the store would replace by a placeholder ([Opaque strings](#opaque-strings)): that is a failed call.

A call for a summary that is refused or fails is treated as a window's ([When a call does not give notes](#when-a-call-does-not-give-notes)): after `derive.tries` charges that asking is passed over, until `--redo` asks again or the asking is another one. It is another when what would be sent changed, and also when the entry's records, the provider, the model or the instruction did, though the same text would be sent. The notes and the tags written before it are kept. By the tool `claude`, a summary needs of `llm.anthropic.tool.arguments` what a call for tags needs (Tags), and the default gives it. A list that does not bind asks for no summary and by itself stops no run: the run says so once on stderr, `no summary is asked in this run: ` and what the list needs, and writes its notes as it did. A call for tags with such a list still ends the run wherever the run reaches it, as Tags says.

A summary is kept in the store, in an entry of its own under the capture label `summary:<the entry's id>`, one record for each answer bilbo keeps; the last record is the summary in force. That entry is of the kind `summary`, which no reader reads, and it belongs to no entry: it is in no index, `bilbo recall` never finds it, an `--in` that names its entry or a word does not take it in, and no list of `bilbo digest` ranks it. Named by its own id, or tagged by hand, it is an entry as any other. Every run that brings the index up to date passes over it and says nothing of it ([`bilbo reindex`](#reindex)). [`bilbo read`](#the-outline) prints the summary in its entry's header; a read of the summary's own entry says that its kind cannot be read. A summary is written again when what it was written of changed: a file's records, or a session's notes. A key that changes, `derive.summary.window`, `derive.summary.most` or `derive.summary.least`, writes none again. Until it is written again, `bilbo digest` shows the one it has: a model's words about the entry as it was when this summary was written.

When nothing is left to summarise, a file that is gone, emptied or left with white space alone, or a session whose notes cover every record and hold no note, a run that takes the entry retires its summary: it appends a record that is none, and no row and no header shows one. A run takes an entry for that as it takes one for a summary: `derive.in` or `derive.all` names it, `derive.not_in` does not, and it stopped growing or the run names it. So a file withdrawn a moment ago waits until its records are sealed `derive.quiet` ago, and a run that names it retires its summary at once. A `--redo` that stopped part way retires nothing: the summary it found is still about the same records. An entry neither list names any more keeps the summary it has. A forgotten entry's summary is not retired.

bilbo keeps the charges of a call that is failing, and the asking that was passed over, in a file of its state folder, `derive/summaries`. What was written is in the store, so on another machine, or if that file is lost, no summary is asked again while what it was written of is the same, unless `--redo` asks. An asking that was passed over is asked again then, and its charges begin again.

Turned off again, a run asks for no summary. The summaries already kept stay, and `bilbo digest` shows them until `digest.summary.enabled` is `false`: the first key stops the calls, the second hides the summary field on the digest's rows.

### --redo

`--redo` makes due every entry whose newest notes were written under another instruction, provider or model than the ones in force, and every entry with a stretch that was passed over, as a new generation of its notes from its first record. It never writes again what the instruction, provider and model in force wrote in full. The way is no part of this: the same model of the same provider, reached by `tool` after `api`, is the same writer, and nothing is redone. With `derive.tags.enabled`, it also asks again for the tags of an entry whose last answer was under another instruction, provider or model, or whose asking was passed over. With `derive.summary.enabled`, it also writes again the summary of an entry whose last one was written under another instruction, provider or model, and asks again an asking that was passed over.

### --dry-run

A dry run builds the same plan and prints it, and does nothing else: it takes no lock of its own (it reads the store as `recall` does), starts no program, writes no file and calls no provider; of the key it says only its source: whether its variable is set, or the program a `key_command` names, not run. Its lines, each absent when it has nothing to say:

```text
off: derive.enabled is false; a run would send nothing
kinds: session (built in, 9f86d081884c7d65)
named: 412 entries by derive.in, 14 of them left out by derive.not_in
due: 37 entries
not due: 12 still growing, 340 covered, 9 belong to another entry, 2 passed over, 1 with labels not current
this run: 20 calls for 14 entries, 380122 tokens of records to send (derive.calls 20)
provider: anthropic, via api, model claude-haiku-5-5, at https://api.anthropic.com/v1/messages
version: 2026-10-21
key: the variable ANTHROPIC_API_KEY, which is set
```

While `derive.all` is not empty the `named:` line reads `named: <n> entries by derive.all and derive.in, <m> of them left out by derive.not_in`: `<n>` counts the entries either list names whose labels are current, one of a kind with no instruction among them but no conversation that `derive.all` does not name, and `<m>` those of them `derive.not_in` leaves out. The other lines are as above.

`headers:` and `extra:` follow when they are set. By the way `tool` the lines after `this run:` are `provider: anthropic, via tool, model <model>, effort <effort>, program <program>`, then `arguments:`, `inherit:`, `environment:` and `project_files:`, each with its value.

With refs, every count is of the refs alone, and each ref has one more line, `entry`, in five fields apart by tabs: the entry's id, its state (`due`, `covered`, `passed over` or `left out: ` and why), the id of its note entry or `-`, and how many notes its newest generation holds. With `derive.tags.enabled`, a line that starts `tags:` follows `this run:`, and each ref has a `tags` line after its `entry` line; the walk that counts this run's calls gives the calls for tags their turn. The `tags:` line names the instruction in force as the `kinds:` line names a kind's: `instruction (built in, <id>)`, or `instruction (<file>, <id>)` when `derive.tags.instruction` names a file. With an empty list the line is `tags: none to pick from: derive.tags.pick is empty` and names no instruction: the file is not read then.

With `derive.summary.enabled`, a line that starts `summaries:` follows `this run:` and `tags:`, and each ref has a `summary` line after the `tags` lines: `summary`, the entry's id and its state, apart by tabs.

```text
summaries: 731 entries due; this run 6 calls, 14210 tokens to send; instruction (built in, 7fdf9f0d93f443e3)
summary	01M6ZGE4KTBYYH07AS2KVMSCAF	written
```

A plan cuts into windows only the due entries its run can reach: in the run's order, the first `derive.calls` + 1 with a window that is not passed over, and any other with a recorded window charge. The entries `named:`, `due:` and `not due:` count, and the entries due on the `tags:` and `summaries:` lines, are the same whatever `--calls` is, and an `entry` line says `due` of an entry past that reach too; what the lines say this run sends can change with it. A dry run with a larger `--calls` can cut more entries, so it can take longer, and it holds the store's lock in shared mode through its planning and through the count of the notes of the entries named on its command line: a `bilbo remember` waits for it meanwhile.

On a terminal the dry run is a message, facts and tables. `derive is off; a run would send nothing` stands first with `○` and each reason dim under it, when a reason says it is off. `kinds:`, `named:`, `due:`, `not due:`, `this run:` and the `tags:` and `summaries:` lines are facts, each key dim, every number with its noun (`this run: 1 call for 1 entry, 1 token of records to send (derive.calls 20)`). With an entry named on the command line, `entries:` and, when they are on, `tags:` and `summaries:` are bold headings over tables, one row an entry, its id in bold. A scope that cannot be trusted ends the view after `kinds:`, with the error on standard error and exit 1. On an agent's terminal the plain lines are printed with each field escaped, tabs kept: the path of an instruction's file and a provider's line are text from a config. A pipe gets the plain lines above, unchanged.

The lines above it stay about notes: an entry of a kind with no instruction counts in none of them but the second form of `named:`, and its `entry` line says `left out: no instruction`, unless its labels are not current, which is tested first: then it counts in `not due:` and its `entry` line says `left out: labels not current`. Its `summary` line says what its summary is. That state is `due`, `written`, `passed over`, `not due: notes not complete`, `not due: no note`, `not due: short`, `not due: no reader reads its kind`, `not due: forgotten`, or `not due: ` and why the entry is left out or `still growing`. The walk gives a summary's call its turn after the entry's windows and its tags; for an entry whose windows are still to be called it counts the call and no token, since what will be sent is not written yet. With a list of `llm.anthropic.tool.arguments` that does not bind a call to its model (Tags) it counts no call for any summary, since the run asks for none. The line names the instruction in force as the `tags:` line does.

### The timer

Once [`bilbo setup`](#setup) has installed it, a timer runs `bilbo derive` every `setup.derive.every`, which is 30 minutes unless you set it. It is installed whether or not derive is on: while `derive.enabled` is false, `llm.provider` is empty, or `derive.all` and `derive.in` are both empty, its runs send nothing, and setup's tab-separated row, when the timer is in place, ends its detail with the first of them that the config file and the unit leave so, as `derive.enabled is false in the config and the unit`.

The unit carries the folder variables setup saw, a `PATH` and no other variable: a key your shell sets in a variable does not reach it. Set `llm.*`, `derive.*` and `paths.*` in the config file. Its `PATH` holds the folders of the enabled tools setup found, `claude` and `codex` among them, so a provider that goes through a tool is found by its name; a program in another folder is given by its full path.

### Files

`<state>/derive/` holds seven paths: `lock` (the run's lock, held to its end), `spool/` (the blocks waiting for a replay), `failed` (the windows charged, one line each, and one line that marks the entry the next run begins after), `log` (one line for each attempt, mode 600) and `work/` (where the tool runs at `derive.at_once = 1`, and where a model is made ready whatever `derive.at_once` is). With `derive.at_once` over 1 it also holds `work-1/` to `work-<n>/`, one for each call that can be out, each made when a tool's call first runs in it: a tool's folder is emptied before each call, so two calls that are out together never share one, and a run whose calls never overlap uses `work-1/` alone. A lower `derive.at_once` removes none of them. The log holds no text of a record. bilbo refuses the lock, a block and the file of charges when it is a link, has a second name, is no regular file or is not yours alone; the folders are not checked. A line of `failed` goes when its window is answered or passed over, and when its entry's windows have moved on. If a run dies between keeping its notes and bringing the index up to date, the notes are in the store and the next `bilbo refresh` indexes them; until then `bilbo derive` says the index is behind and sends nothing. It also holds `tagged`: what each entry was answered about tags, the asking that was passed over, and the charges of the asking that is failing. The log has a second line form, `t1`, for a call for tags. And `summaries`: the charges of a call for a summary that is failing and the asking that was passed over. An answer for a summary waits in `spool/` under a name of its own, `<number>.summary`, which a bilbo from before the summaries leaves where it is. The log has a third line form, `u1`, for a summary: one line for each attempt of a call, and one with no call behind it whose third field is `passed`, for an asking the run decided to pass over at `derive.tries` charges, or `retired`, for a summary it decided to retire. Such a line is written when the decision is kept in `spool/`: the charges' file, `derive/summaries`, or the store takes it at the replay, which drops it when the entry changed in between.

### Output

Standard output, two lines:

```text
entries <n>, calls <n>, notes <n>, dropped <n>, refused <n>, failed <n>
tokens in <n>, tokens out <n>, seconds <n>
```

`entries` are the entries a call was made for, `calls` every attempt, `notes` the paragraphs kept, `dropped` the paragraphs a check dropped, `refused` the calls the provider declined and `failed` the failed calls, the cut answers and the answers with no note kept. Each refusal, each failed call and each window passed over has a line on stderr. A run that is off, or that finds another derive running, prints nothing on standard output. A run that cannot trust the labels or the scope prints nothing on standard output either, to a pipe or a person, unless a replay of that run had already committed work: then a person reads a `▲` summary (its first line and no counts or measure line, for example `▲  wrote 1 note`) before the failure on standard error, and the exit code is the failure's. On a terminal the two lines come as one summary. Its first line is the first of these that is so, counted over what the run's replays wrote: `wrote <n> notes`, `wrote <n> summaries`, `retired <n> summaries`, `updated <n> entries` (entries tagged, each once), else `wrote no notes`. Its mark is `▲` when a call was refused or failed, the run ended early, a replay dropped work or stopped part way, or the close was refused or failed; else `◆` after a change, else `◇`. Under it come `<n> entries, <n> calls, <n> dropped, <n> refused, <n> failed` with zeros left out, and `<n> tokens in, <n> tokens out in <span>` when a call was made. When the calls could not be logged, a write that went through still takes `▲` and says `the calls were not logged: <error>` on stderr, and the exit code stays 0 when nothing else failed. It shows `writing what an earlier run left`, `planning`, `asking the model: <n> calls made` and `writing what came back` as progress; while `derive.at_once` is over 1 the third also says how many calls are out, `asking the model: <n> calls made, <k> out`, or `asking the model: <k> out` before a call has returned; the count is of calls that returned, a retry included, and a window passed over or a summary retired is no call. A call for tags counts in `entries`, `calls`, `refused`, `failed` and the tokens; `notes` and `dropped` are of notes alone. A call for a summary counts as a call for tags does. A run that kept summaries says `summarised <n> entries` on stderr (`summarised 1 entry` for one, a count of 1,000 or more with commas).

### Exit codes

| Code | Meaning |
|---|---|
| 0 | done, also when derive is off, nothing is due or another derive runs; a second derive that finds the store held longer than `store.wait` exits 1 with `another bilbo is writing the store` |
| 1 | a failed call, a ref that is refused, a provider that stays busy or stops the run, labels that cannot be trusted, a store or index failure, or a file refused, or an entry `exclude` could not be asked of, while derive ran the follows again for another bilbo |
| 2 | usage or config error |

## setup

```text
bilbo setup [--ask] [--claude <program>] [--codex <program>]
            [--agy <program>] [--notes <folder>] [--plugin <folder>]
bilbo setup --remove [--claude <program>] [--codex <program>]
            [--agy <program>]
```

Makes a machine ready for bilbo: a notes folder that is followed, the plugin in Claude Code, Codex and AGY, the plugin's hooks trusted in Codex, and two timers, one that runs [`bilbo refresh`](#refresh) and one that runs [`bilbo derive`](#derive). Run by a person at a terminal, it shows screens that ask what is not decided yet and what it will do, and it acts only after a yes ([The screens](#the-screens)). Run any other way, it asks nothing, and `--ask` is a usage error. Run it again at any time, and after every new bilbo: a step that is as it should be is `kept`. `--remove` takes the plugin, the timers and the API key setup keeps out again ([Removing it](#removing-it)).

### The screens

`bilbo setup` shows its screens only to a person: standard input and stderr are the same terminal, `TERM` is set and is neither empty nor `dumb`, and no agent runs bilbo ([Terminal view](configuration.md#terminal-view)). Anywhere else it asks nothing and runs from the config file, the variables, the flags and the defaults.

The screens come in this order, each only when it is due. A plain run shows a screen only while what it would set is undecided; the table says when each screen shows and what its answer writes. `bilbo setup --ask` shows each screen that applies, starting from what is set now, and writes a tool's switch only where your answer differs from it, the agents' folder by its own rule below, a Yes to the model, also one you leave as it was, adds `session` to `derive.all` when the save carries the model's answers ([The API key](#the-api-key)).

| Screen | A plain run shows it when | `--ask` shows it when | Its answer writes |
|---|---|---|---|
| `Which tools should bilbo work with?` | a tool is found whose `setup.<tool>.enabled` no file and no variable sets | a tool is found whose switch no variable sets | `setup.<tool>.enabled` for each tool it lists; the box is also its tool's sessions folder's `[[follow]]` table |
| `Search your own notes too?`, then, after a Yes, `Which folders should bilbo search?` | no config file declares `follow` | always | `[[follow]]` tables of the kind `markdown` ([The folder list](#the-folder-list)) |
| `Should a model write notes about your sessions?` | no file sets `derive.enabled`, and the follows keep sessions | the follows keep sessions | `derive.enabled` |
| `Which account should bilbo use for the model?` | the model question was answered Yes | the same | `llm.provider`, the provider's `via`, and `derive.all` with `session` added; for Claude Code's login also `llm.anthropic.tool.program`, the path setup found, when no file sets it and the login was not the account already |
| `What is your Anthropic API key?`, or OpenAI's | the account is an API key | the same | the key, kept outside the config file, and the provider's `api.key_command` ([The API key](#the-api-key)) |
| `Apply these changes?` | always | always | nothing: a yes starts the save |

The follows keep sessions when the `follow` list the answers plan holds a table of the kind `session`, or a table with no kind, which may hold sessions. Where the model's question is due but the follows keep none, it is skipped with `No tool is checked, so setup skips the AI notes part.`, or `bilbo isn't set to keep any sessions, so setup skips the AI notes part.` when a tool is on. Where it is due, the follows keep sessions, and a variable sets `derive.enabled`, `llm.provider` or a provider's `via`, it is skipped with a sentence that names the variable that decided, as `Setup skips the AI notes questions while BILBO_DERIVE_ENABLED is set.` A tool found whose switch a variable sets is not listed, and the screen says what the variable does: `BILBO_SETUP_CODEX_ENABLED is set, so setup will leave Codex out.` With no tool found, the screen says `bilbo couldn't find Claude Code, Codex or Antigravity.`

The folder your agents write notes in is `setup.notes`: the folder `--notes`, a variable or the config file names, else its default, bilbo's own notes folder. A Markdown folder you follow is never taken for it. The save writes `setup.notes` with that folder, unless a variable sets it or the file sets that folder already, and its `[[follow]]` table when it is not followed yet. `--notes` beside a variable that names another folder is a usage error. A folder that cannot be one ends the run before the first screen, with exit 1: a file, a path at or under the config file, a folder followed as another kind or with none, a path with a control character, a folder inside the store's root, or one that holds or lies in a Markdown folder you follow.

The screens use these keys:

| Key | Does |
|---|---|
| ↑ ↓ | move in a list, round from the last row to the first; choose a match while a path is typed |
| Space | check or uncheck the row under the cursor; a space in a typed path |
| ← → | switch between Yes and No |
| `y`, `n` | answer a Yes or No at once |
| Enter | take the answer; on the add row, add the typed path |
| Tab | complete the typed path with the marked match |
| Backspace | take back the last character typed |
| Esc | clear a typed path; anywhere else, cancel |
| Ctrl-C | cancel |
| Ctrl-D | nothing |

The last screen shows what setup will do in a box headed `Setup will`, and asks `Apply these changes?`, on Yes. Setup saves and installs nothing until you answer Yes. Before then, Ctrl-C cancels setup. Esc cancels too, except while you are typing a folder path, when it clears the path. Cancelling, answering No at Apply, or closing the terminal during the questions leaves everything as it was and exits with code 1.

A Yes to the model that you apply and that turns sending on lets bilbo send text from all the finished sessions it keeps to the provider you choose for AI notes, those of a tool you uncheck later and those kept by hand among them. A default follow that a later bilbo adds, as AGY's sessions folder, lets a pass keep sessions it did not keep before: their finished top-level entries can then be sent under the settings in force at that run, with no new question. With a key left for later, sending stays off; with a key setup could not keep, the save writes none of the model's answers ([The API key](#the-api-key)). Setup adds no Markdown files to that choice. Your existing choices still apply, including any Markdown allowed by `derive.in` or `derive.all`. Anything you excluded with `derive.not_in` stays out.

The screens are laid out in 80 characters: in a narrower window each row is cut at the window's edge. A list taller than the window shows the rows around the cursor, with a line such as `<n> lines above · make the window taller to see them` on each side that has rows out of sight. While the screens are open the terminal does not show what you type, and a key arrives as you press it; setup puts back the terminal attributes it saved when the screens end, also when you cancel; wrapping is left on and the cursor shown. While the steps run, a mark turns beside the step that runs, and the terminal is as you had it. A setup killed from outside while a question is open can leave the terminal changed: in zsh Ctrl-C does nothing, and in every shell long lines stop wrapping. `reset` puts both back.

### The folder list

A yes to `Search your own notes too?` lists the folders setup finds, each checked: the vaults Obsidian lists in its `obsidian.json`, then the folders of [`setup.suggest`](configuration.md#keys) that are there. A vault you do not follow yet says `(Obsidian vault)` while the cursor is on it. Under `--ask` the Markdown folders you follow come first, checked, and a folder found that you do not follow is unchecked. The last row adds a folder you type. Enter on a folder's row, or on the empty add row, takes the checked folders.

A folder found is left out when it is followed already, is a tool's sessions folder or bilbo's own notes folder, lies in the store's root, or overlaps the folder your agents write notes in. On macOS a folder in `~/Documents`, `~/Desktop`, `~/Downloads`, `~/Library/Mobile Documents` (iCloud Drive) or `/Volumes`, or a link whose own text leads there, is not listed, and setup says so: `Setup skipped ~/Documents/vault.` macOS keeps a timer's run out of those folders, whatever a terminal can read. Move the folder, or give bilbo access in System Settings and follow it by hand with [`bilbo remember --follow`](#follows).

On the add row, type or paste a path that starts with `/` or `~/` (your home folder). While you type, the folders under the path's last `/` whose names hold the letters typed after it, in that order and in either case, show under it, at most `setup.complete.most` of them; Tab takes the marked one. A text with no `/` that does not start with `~` is matched in your home folder. A hidden folder shows only once a dot is typed. Setup reads one folder's names at a time, at most `setup.complete.names` of them, and typing never waits for the disk. Enter on a typed path, and the look at the stored key when the key question opens, also wait for the disk off the keys' thread: until they answer, Ctrl-C cancels at once, Esc clears the path whose probe is pending (a late answer is ignored, and the keys typed meanwhile are dropped) or cancels at the key's look, and every other key waits, then applies.

Enter adds the folder the path names, never a match you did not take, and refuses, with the reason under the path: a path that does not start with `/` or `~/`; your home folder itself; on macOS a folder in one of the places above, by its path or where a link leads; nothing there, a file, or a path bilbo cannot look at; a path that holds a character bilbo can't keep in its settings; a folder inside the store's root; one that overlaps your agents' notes; and one followed already as another kind than Markdown, or with none. A path whose own spelling is in one of the places above is refused before anything of it is looked at; of a link, setup reads the link's own text to see where it leads. A folder already in the list is checked again.

Each checked folder is followed as Markdown, in a `[[follow]]` table of the kind `markdown`. Adding a folder only makes it a Markdown follow. Under `--ask`, unchecking a folder takes out the tables of the kind `markdown` that come to it, and a No to `Search your own notes too?` takes out those of every folder of yours. A table with no kind, of another kind, of a single file, or in one of the macOS places above is no row and is never changed.

### The API key

With an API key's account, setup asks for the key itself. Stars hide the key, and a key that holds white space is refused: `The key contains a space. Use Backspace to correct it.` Before the question setup says where it will keep the key: in your macOS keychain through `security`, in your login keyring through `secret-tool` on Linux, and where setup does not find that program on `PATH`, in a file only you can read, `keys/<provider>` in the state folder, of mode 600 in a folder of mode 700. The keychain's and the keyring's item is named [`setup.key.service`](configuration.md#keys), `bilbo` unless set, with the provider's name, `anthropic` or `openai`, as its account; the keyring's label is `bilbo: <provider> API key`.

The config file holds no key: setup writes the command that prints it as the provider's `api.key_command`, with the program by the path setup found it at, and `bilbo config` prints it.

| The key is kept in | `key_command`, its texts in order |
|---|---|
| the keychain | the path of `security`, `find-generic-password`, `-s`, the service, `-a`, the provider, `-w` |
| the keyring | the path of `secret-tool`, `lookup`, `service`, the service, `account`, the provider |
| the file | `/bin/sh`, `-c`, `IFS= read -r key < "$1" && printf '%s\n' "$key"`, `sh`, the file's path |

The key reaches `security` and `secret-tool` on standard input, never as an argument. `security` takes a line of 4,096 bytes at most: a longer key is refused before `security` starts. A path of the program or of the file that is not UTF-8 cannot be written into the config, and the key is not kept.

The key is kept only after the yes to `Apply these changes?`, inside the save: once setup has seen that the config file is still what it read, it keeps the key, reads it back, and then writes the config. Meanwhile the screen says `Saving your API key in the keychain`, `Saving your API key in the keyring`, or `Saving your API key` for the file. When the key could not be kept, or the key read back is not the one typed, the screen says `bilbo couldn't save your API key.` or `bilbo couldn't confirm your API key was saved.`, with bilbo's reason and `Your AI notes settings haven't changed.`; the save writes the run's other answers and none of the model's, and, once that save is written, the run exits 1; a save that is refused leaves the config as it was. When the config file is one setup does not write, a link as a Nix-managed one is, or its write fails, and the answers change a byte of it, setup writes nothing, prints the settings to set by hand, runs no step, and exits 2; a key it kept stays kept, and the last of those lines says whether the key was saved: `your API key is saved in <place>`, or that it was not. When the key is all there is to save, the config is not touched: the key is kept, the screen says `No setting changed in <file>`, and the steps run. No byte the store's program printed is shown. On Linux a keyring that is locked or was never made refuses the key, and the screen adds `Your login keyring may be locked or not set up yet.`

What an empty line does goes by what setup finds when the question opens. When `key_command` is setup's own, it reads the key back once, from its key store, and keeps nothing of what came back; it runs no other command.

| When the question opens | The last line ends | An empty line |
|---|---|---|
| `key_command` holds a command that is not the one setup writes for this machine | `leave it empty to keep the current key command` | keeps it; setup never runs it |
| `key_command` is setup's own, and the key comes back | `leave it empty to keep the current key` | keeps the key |
| `key_command` is setup's own, and the store could not be asked; or `key_command` is empty, `derive.enabled` is true and this account is the one in force | `leave it empty to keep your key settings` | keeps the key settings |
| anything else, setup's own command over an empty slot among it | `leave it empty to add it later` | `No key entered`: AI notes stay off, and setup's own command, where it stood, is written `[]` |

On Linux `secret-tool lookup` answers for a locked keyring as for an empty one, so setup takes a locked keyring for no key there.

### Before it writes

In an installation, a usage or config error, a store root that holds bilbo 0.20's `notes/` or `library/`, a state or cache folder inside the root, and a folder setup would make or write notes into inside the root, by its own path or through a link, end the run with exit 2 before anything is written or started. Those folders are the notes folder, one that is followed already among them; the config file's folder, when a follow is to be saved; the timers' logs; and the units' folder. It opens no store and waits for no bilbo that writes one.

With a person at a terminal, setup also stops before the first screen on: `--notes` beside a variable that names another folder, a usage error; a folder for your agents' notes that cannot be one, exit 1 ([The screens](#the-screens)), checked before the checks above, so it gets its own sentence; a config file that is a key's file, `keys/anthropic` or `keys/openai` in the state folder, or a link that names one, with `<file> is the config file: bilbo keeps no key there`, exit 2; and a kind in `derive.all` that `bilbo derive` would refuse, with `derive`'s own sentence, exit 2. The checks above are made again on the config bytes the answers give, when there are any, before the key is kept: one that fails there saves nothing, keeps no key and runs no step. The config file's folder is checked there, on the proposed bytes, whatever the notes step would do.

### The steps

Seven, in this order. No step stops the next, but `codex-hooks`, which runs only when the `codex` step ended `installed`, `updated` or `kept`.

| Step | What it sees to |
|---|---|
| `notes` | The folder [`setup.notes`](configuration.md#keys) names is there and is a `[[follow]]` of the kind `markdown` in the config file, written as [`bilbo remember --follow`](#follows) writes one. With the key at its default and a Markdown folder followed that is there, a run with nobody at the terminal keeps that folder and makes none; a person's run makes the folder `setup.notes` names ([The screens](#the-screens)). A folder followed as another kind, or with no kind, fails the step: give its follow `kind = "markdown"`; a person's run stops before its first screen instead. After a run that saved answers, a follow this step would have saved went in with them: the row then says only that the folder was made, or that it is kept. |
| `claude` | Claude Code has the marketplace `bilbo` from the plugin's folder and the plugin `bilbo@bilbo` from it, in the user's scope, turned on. |
| `codex` | The same in Codex, at the version the folder's own `plugins/bilbo/.codex-plugin/plugin.json` names, and installed from the plugin's folder. A folder whose file names no version fails the step. |
| `codex-hooks` | Codex lists exactly the hooks the plugin's `hooks/hooks.json` declares, each with that file's command, matcher and timeout, turned on, not run in the background (`async`) and with no limit on the context it adds, and trusts them: Codex skips a plugin's hook it does not trust, in silence. A hook Codex lists with another command, as `async` or with such a limit is not trusted, and the step fails. The trust is written through `codex app-server`, for bilbo's hooks alone, beside every other entry Codex keeps. |
| `agy` | AGY has one copy of the plugin, whose files are the folder's, turned on. |
| `refresh-timer` | A timer runs `bilbo refresh` every `setup.refresh.every`. |
| `derive-timer` | A timer runs `bilbo derive` every `setup.derive.every`. |

An API key is no step: a person's run keeps it in the save, before the steps ([The API key](#the-api-key)).

The plugin's folder is the one [`setup.plugin`](configuration.md#keys) names. With the key empty, its default, it is a copy of the plugin this bilbo carries: for each tool it found, setup writes `plugin/<tool>/<id>` in the state folder, where `<id>` names the plugin's content, and it never changes a copy it wrote. A copy stays until `bilbo setup --remove`, because a Claude Code session that is open runs the plugin's hooks from the copy it started with. A new content gets a new folder beside the old ones. Claude Code reads that folder at each start, and Codex's lists fail while it is gone: leave it where it is. A folder `setup.plugin` names is used as it is, and setup writes no copy for it. Before it runs a command, setup reads the file each tool installs from in that folder. A file that names another marketplace or plugin than `bilbo`, takes the plugin from another folder than `./plugins/bilbo`, makes it depend on other plugins, or is no regular file, fails the tool's step: nothing is added to the tool and nothing is taken out of it. Each tool is changed through its own commands and never by writing its files. A plugin that is turned off, that comes from another folder or another version, or whose copy differs, is taken out and installed again. Nothing of another name is changed: not another plugin or marketplace, not a hook of yours, not bilbo 0.20's launch agents. When a tool lists another plugin from the marketplace `bilbo`, or `bilbo@bilbo` in another scope, the step changes nothing and fails, naming it: Claude Code takes every plugin of a marketplace out with the marketplace.

A tool whose program is not on `PATH` is `skipped` while its key is at the default, and `failed` when you named the program. `setup.claude.enabled = false`, or the same key of `codex` or `agy`, keeps setup's hands off that tool: its step is `skipped`, in a removal too, and a plugin already in the tool stays as it is.

A step that fails part way puts nothing back. Its row names the command that failed and says nothing of what the tool then holds: a command can do its work and then fail, or hang past `setup.wait`, so the tool can be without the plugin it had, or with it. The next `bilbo setup` looks and goes on from what it finds.

### The timers

On macOS setup writes a launchd agent for each timer, `io.github.delucca.bilbo.refresh.plist` and `io.github.delucca.bilbo.derive.plist` in `~/Library/LaunchAgents`, and loads it with `launchctl`. On Linux it writes `bilbo-refresh.service`, `bilbo-refresh.timer`, `bilbo-derive.service` and `bilbo-derive.timer` in `$XDG_CONFIG_HOME/systemd/user`, else `~/.config/systemd/user`, and enables and starts each timer with `systemctl --user`. The files in [`docs/reference/timer/`](timer/) are what it writes for a bilbo at `/opt/bilbo/bin/bilbo`, a home at `/home/me` and the three tools in `/home/me/.local/bin`.

A unit runs this bilbo by its own path, so a bilbo at another path needs a new `bilbo setup`. It carries `HOME`, `BILBO_CONFIG`, `XDG_CONFIG_HOME`, `BILBO_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME`, each as setup's own environment had it, and a `PATH`: the folder of each enabled tool setup found, then the folders of `setup.timer.path`. It carries no other variable: set every other key in the config file. A program a timer's run starts from another folder is named by its full path in its own key, or its folder is added to `setup.timer.path`. Each run appends what it prints to `refresh.log` or `derive.log` in the folder `setup.timer.logs` names, the folder `timer` of the state folder unless set; the files grow without a bound and can be deleted at any time.

A timer is `kept` only when its files hold exactly what setup would write, the scheduler has it loaded and its log's folder is there. A file that differs is written again, whoever changed it: put lines of your own in a systemd drop-in, which setup never reads. Setup unloads a timer before it writes its files, so a timer it leaves loaded runs what its files say. A step that fails says which command failed, and claims no more of the timer than that. After an unload that failed no file was written; whether the timer is loaded after any command that failed is for the next look. On Linux an unload and a load are several commands, so a timer can be left part way: stopped and still enabled, or enabled and not started. The next `bilbo setup` reads what is there and goes on from it. A log that is a symbolic link, or that is there and is no regular file, fails the step before anything is loaded, and so does a path or a value a unit cannot carry: one that is not UTF-8, or that holds a control character, U+FFFE or U+FFFF. The row names the character, as `U+000A`. Two `bilbo setup` at once on one machine are not planned for. On a Linux with no `systemctl`, or whose `systemctl --user is-system-running` says `offline`, the two timers are `skipped`; any other answer it does not know, or none in `setup.wait`, fails them.

A unit under an older name (`io.github.delucca.bilbo.remember.plist`, `bilbo-remember.service`, `bilbo-remember.timer`), installed by hand from an earlier bilbo's files, is not setup's: unload it and delete it yourself, or two timers run `bilbo refresh`.

### Output

With nobody at the terminal, a setup that runs its steps prints on standard output seven rows, the fields apart by tabs:

```text
notes<TAB>installed<TAB>made /home/me/.local/share/bilbo/notes and followed it in /home/me/.config/bilbo/config.toml, after the default follows it would replace
claude<TAB>installed<TAB>bilbo@bilbo from /home/me/.local/state/bilbo/plugin/claude/6c296ac01b6fcd16
codex<TAB>installed<TAB>bilbo@bilbo from /home/me/.local/state/bilbo/plugin/codex/6c296ac01b6fcd16
codex-hooks<TAB>installed<TAB>Codex trusts 2 hooks of bilbo@bilbo
agy<TAB>installed<TAB>bilbo from /home/me/.local/state/bilbo/plugin/agy/6c296ac01b6fcd16
refresh-timer<TAB>installed<TAB>every 10m, log /home/me/.local/state/bilbo/timer/refresh.log
derive-timer<TAB>installed<TAB>every 30m, log /home/me/.local/state/bilbo/timer/derive.log; derive.enabled is false in the config and the unit
```

The second field is `installed` (it was not there), `updated` (it was there and not as wanted; the detail says how), `kept`, `skipped` (it cannot be done here, or you keep the tool out) or `failed` (the detail says why). When the `derive` timer is in place, the detail of its row ends with the first that holds of `derive.enabled is false in the config and the unit`, `llm.provider is empty in the config and the unit` and `derive.in is empty in the config and the unit`, the last only when `derive.all` is empty too; `derive` sends nothing while one holds. The row reads the config file and the variables the unit carries, and none of your shell's `BILBO_DERIVE_` or `BILBO_LLM_` variables. It speaks for those two alone: a variable a systemd drop-in or the manager's own environment sets for the service is not in it. A tab or a line feed in a path is written `\t` or `\n`.

A person's run prints the same rows when standard output is a pipe or a file: you still answer on the screen, and the pipe gets the rows once setup runs its steps, or nothing when setup stops before them. When standard output is the terminal too, a person reads a sentence a row after the screens and an empty line, with an `API key` line before `AI notes` when the run asked for a key, and a tally:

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

The tally counts the lines shown, as `set up`, `updated`, `already set up` and `left out`. When a line failed it says `<n> of <m> steps failed`, then `To enter your API key again, run bilbo setup --ask` when the key's line is one of them, else `To try it again, run bilbo setup`, or `To try them again, run bilbo setup` for more than one.

When a step failed, standard error says which: `1 step failed: codex; bilbo setup tries it again` (`bilbo setup --remove tries it again` after a removal). A setup at a person's terminal says it only when standard output is not the terminal, where the tally says it; a removal always says it. Before that line, standard error holds what the `notes` step's save said, in the words of `bilbo remember --follow`: the lines to add to a config file setup cannot write, or a warning that the file's folder could not be synced. A person's screens are on standard error too: after the yes they say `Saved your settings in <file>`, or `No setting changed in <file>`, and end with `Done. Start a new session in <tools> to use bilbo.` (the tools whose step was set up, updated or kept), `Done.` when none was, or `Setup couldn't finish.` after a failed step or a key that was not kept; that last line promises nothing of the timers, whose rows say what they did; a save that stopped ends them with `Setup stopped.` and its reason on standard error.

### Removing it

`bilbo setup --remove` takes out what setup put in: the plugin `bilbo` and the marketplace `bilbo` from Claude Code and Codex, by their own commands, whatever folder they came from; the trust entries Codex keeps for the hooks of `bilbo@bilbo`, through `codex app-server`; AGY's copy of the plugin; the two timers, unloaded and their unit files deleted; and the API key setup keeps for each provider. It asks nothing, also at a person's terminal, and prints seven rows, `claude`, `codex-hooks`, `codex`, `agy`, `refresh-timer`, `derive-timer` and `api-key`, each `removed` (it was there and is gone, seen in a second look), `absent` (it was not there), `skipped` or `failed`:

```text
claude<TAB>removed<TAB>bilbo@bilbo and the marketplace bilbo
codex-hooks<TAB>removed<TAB>2 trust entries of bilbo@bilbo
codex<TAB>removed<TAB>bilbo@bilbo and the marketplace bilbo
agy<TAB>removed<TAB>bilbo
refresh-timer<TAB>removed<TAB>bilbo-refresh.timer
derive-timer<TAB>removed<TAB>bilbo-derive.timer
api-key<TAB>removed<TAB>anthropic, openai
```

For the key it does two things and promises no more: for each provider it takes out the item named `setup.key.service` and the provider in the keychain or the keyring this machine has the program for, and the file `keys/<provider>` in the state folder, whatever a `key_command` says; and it changes no byte of the config file, so the text of every key command stays as it was. The `api-key` row is `removed` with the providers for which it took out a key or the leftover of an interrupted keep, `absent` with `no key under <service>`, or `failed` with the first reason, also when another key was taken out. On Linux a locked keyring looks empty to it. A key's file bilbo cannot read is left where it is, and the row says `failed` with the reason. A config file at a key's file's path is never touched: the row says `failed` with `<file> is the config file: bilbo keeps no key there`.

It deletes every copy of the plugin that setup wrote for each tool whose row is `removed` or `absent`. The copies are one set for the machine's user: a second `CODEX_HOME` or `CLAUDE_CONFIG_DIR` with the same state folder, or a tool that `setup.plugin` points at another tool's copy, loses them too. The next `bilbo setup` there writes them again, if it is the same version of bilbo. It leaves the notes folder and its files, the `[[follow]]` and every other line of the config file, the store, the state and cache folders and the timers' logs: they are yours. It takes `--claude`, `--codex` and `--agy`, and neither `--notes` nor `--plugin`. It does not ask about the store root, so a machine whose root bilbo refuses can still be cleaned. Run again, it changes nothing and says `absent` for every row it can look at: all seven on a machine with the three tools and a scheduler. A tool that is kept out, or not found under its default name, is `skipped` each time, and one named by its flag or key that is not found fails; with no scheduler's program the two timers fail on macOS and are `skipped` on Linux. Another plugin of the marketplace `bilbo` stops a tool's step, as in a setup. Codex's two rows go by one look, made first: when that plugin is there, when Codex's lists cannot be read, or when Codex is kept out or not found, neither the trust nor the plugin is touched, and the `codex-hooks` row says `the codex step was skipped` or `the codex step failed`. Otherwise the trust goes first and the plugin after it, each with its own row: one can be `removed` and the other `failed`, and the next removal, or the next setup, goes on from there. The removal needs no plugin folder and no package: it goes by what each tool lists under the names. On Linux it also stops a run of either service that is in progress, deletes the link systemd keeps for an enabled timer, and reloads the manager; a removal after one that failed part way goes on from what is left, and says `absent` only when nothing is.

### With home-manager

The flake's `homeManagerModules.default` puts the package on the profile and runs `bilbo setup` at each activation, with a `PATH` that opens with the profile's `bin`, so a tool the profile holds is found; `programs.bilbo.claude`, `.codex` and `.agy` name a program that is elsewhere, `.notes` the notes folder and `.plugin` a folder that holds another plugin, given as `--plugin`. `programs.bilbo.tools.claude`, `.codex` and `.agy` are each false or true: false keeps bilbo setup off that tool; true leaves it to `setup.<tool>.enabled` in the config file, which is true unless set. It sets the four `XDG_` folders to home-manager's and unsets `BILBO_HOME` and `BILBO_CONFIG`, so the units hold the same folders whatever shell activates. It unsets every `BILBO_SETUP_` variable of the shell that activates before it sets its own: in an activation these options and the config file are the only sources of setup's keys. And it gives `CODEX_HOME` and `CLAUDE_CONFIG_DIR` the values `home.sessionVariables` has for them, unset when it has none, so an activation from a shell and one from a service install into the same tool homes. `programs.bilbo.settings` holds keys of the config file and their values, each a boolean, a number, a text or a list of them: before setup, each activation writes each key with `bilbo config set`, one command a key, in the environment it gives setup, so a `setup.` key there shapes the timers setup writes. A key changed by hand is set back at the next activation, and a key taken out of `settings` stays in the file. Beyond those keys it writes no config file, and it has no option for a removal. A key that cannot be set, like a setup that fails, does not fail the activation: its line says why, and setup's rows and last line say what is left. Activate again to try a failed step again. A `bilbo setup` typed into a shell is not the same run: it has not the activation's switches, folders and `PATH`, and would install into a tool `tools.<tool>` keeps out. The activation gives setup no terminal at standard input, so it asks nothing, also when you type home-manager switch.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | no step or row failed and, when a key was typed, the key was kept |
| 1 | a step or a row that failed |
| 2 | usage or config error, `--notes` or `--plugin` with `--remove`, `--ask` with `--remove` or with no person at a terminal, and, in an installation, a store root that holds bilbo 0.20's `notes/` or `library/`, a state or cache folder inside the root, or a folder setup would make or write notes into inside the root |

At a person's terminal also: 1 for a cancel (Esc, Ctrl-C, a No at `Apply these changes?`, the terminal closed at a question), an API key that was not kept in a save that was written, a folder for your agents' notes that cannot be one, one inside the store's root among them, and a terminal that could not be put back as it was; 2 for `--notes` beside a variable that names another folder, a config file at a key's file's path, a kind in `derive.all` that `derive` refuses, and a config file the answers cannot be written into, also when a key was not kept, or, in a save that takes the lock, one that changed while setup asked.
