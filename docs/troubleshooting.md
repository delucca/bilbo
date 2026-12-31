# Troubleshooting

This page helps you when bilbo prints a message you do not expect. Find the message or the symptom, read the cause, do the fix.

A diagnostic is shown here as a pipe or an agent sees it, with `bilbo: ` in front. On a person's terminal the line starts with a mark instead and says the same ([At a terminal](reference/commands.md#at-a-terminal)).

## Setup

### A row says failed

A step that failed prints a row like this one, from a `notes` step:

```text
notes	failed	cannot make /home/me/locked/notes: permission denied
```

Cause: a step that fails part way puts nothing back, and its row names what failed. Standard error names the step too, as in the reference's own example, `1 step failed: codex; bilbo setup tries it again`. At a person's terminal setup says it there only when standard output is not the terminal, where the tally says it. Setup exits 1.

Fix: mend what the row names, then run `bilbo setup` again. The next `bilbo setup` looks and goes on from what it finds. [The steps](reference/commands.md#the-steps) says what each step sees to.

### A copy of the plugin cannot be written or deleted

A tool's row says `failed` with a sentence like the first one below, and `bilbo setup --remove` prints a warning like the second or the third on standard error:

```text
claude	failed	cannot write /home/me/.local/state/bilbo/plugin/claude/6c296ac01b6fcd16: permission denied
bilbo: cannot delete /home/me/.local/state/bilbo/plugin/codex: it is not a folder
bilbo: /home/me/.local/state/bilbo/plugin is not a private folder of this user
```

Cause: setup writes the plugin it carries for each tool under `plugin/<tool>` in the state folder. It refuses a `plugin` or a `plugin/<tool>` that is a link, is not a folder, or is not private to this user, and it writes and deletes nothing through one. A failed write fails that tool's row alone. Setup deletes no copy. Only `bilbo setup --remove` does, and its failed delete is a warning that changes no row and no exit code.

Fix: make the folder in the sentence a real folder of mode 0700 that this user owns, or move what is there away, then run `bilbo setup` again. [The steps](reference/commands.md#the-steps) says when a copy is written and deleted.

### A tool is skipped or not found

Cause: a tool whose program is not on `PATH` is `skipped` while its key is at the default, and `failed` when you named the program. A tool you switched off with `setup.<tool>.enabled = false` is `skipped` too.

Fix: name the program with `--claude`, `--codex` or `--agy`, or leave the tool out. [The steps](reference/commands.md#the-steps) has the rule.

### Setup skipped a folder

Setup says `Setup skipped ~/Documents/vault.`

Cause: on macOS a timer's run is kept out of `~/Documents`, `~/Desktop`, `~/Downloads`, iCloud Drive and `/Volumes`, so setup does not list a folder there.

Fix: move the folder, or give bilbo access in System Settings and follow it by hand ([Choose what bilbo keeps](guides/keeping.md#follow-a-folder)).

### A folder belongs to bilbo 0.20

bilbo says `<root>/notes belongs to bilbo 0.20; set BILBO_HOME or paths.root to another folder`.

Cause: the store root holds the `notes/` or `library/` folder of bilbo 0.20, and this bilbo refuses such a root.

Fix: leave `paths.root` at its default, or set it to a folder that holds neither `notes/` nor `library/`. A `BILBO_HOME` left from 0.20 sets the root over the config file, so unset it or point it at such a folder. [Coming from 0.20](install.md#coming-from-020) has the other changes.

### The terminal is odd after setup was killed

Cause: a setup killed from outside while a question is open can leave the terminal changed. In zsh Ctrl-C does nothing, and long lines stop wrapping.

Fix: run `reset`. [The screens](reference/commands.md#the-screens) says what setup does with the terminal.

### A timer runs and nothing is kept

Cause: a unit carries `HOME`, `BILBO_CONFIG`, `XDG_CONFIG_HOME`, `BILBO_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME`, each as setup's own environment had it, and a `PATH`, and no other variable. A unit that still points at the store or the config of the shell setup ran in can be the cause. On macOS it also cannot read the folders of the entry above.

Fix: read `refresh.log` and `derive.log` in the folder `setup.timer.logs` names, by default the folder `timer` of the state folder. [The timers](reference/commands.md#the-timers) says what a unit holds.

## Keeping

### A follow is skipped at every refresh

A refresh prints one line for a default follow whose folder is not on the machine:

```console
$ bilbo refresh
bilbo: skipped /home/me/.codex/sessions: no such file or folder
bilbo: skipped /home/me/.gemini/antigravity-cli/brain: no such file or folder
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 4, raw bytes 2687, stored bytes 1103
```

Cause: "A default follow whose path is not on the machine gets that line at each pass, until a `follow` list in the config file leaves it out."

Fix: none is needed. To silence it, declare the follows you want in the config file: a file that declares one follow drops the default follows ([Configuration](reference/configuration.md#keys)).

### Several kinds claim files

bilbo says `follow <path>: several kinds claim files under <resolved path>: markdown and session; choose one with --kind`.

Cause: a follow with no `kind` reaches a folder where two kinds claim files, such as a folder of AGY conversations with a `.md` file in it.

Fix: set `kind` on that follow in the config file. `--kind` is for a run with a target. [Detection](reference/commands.md#detection) has the rule.

### Nothing to keep

When you run `bilbo remember <path>`, bilbo says `nothing to keep: no kind claims a file under <path>` and exits 1. In a pass over the follows, a follow that claims nothing says so and is no error. When a line that starts `recall still gives` comes with it, notes kept under that follow are still found: see [Recall still gives notes of an empty or missing folder](#recall-still-gives-notes-of-an-empty-or-missing-folder).

Cause: no kind claims a file under the target. For one regular file with no kind to claim it, a saved page needs its origin, and stderr adds `a saved page needs its origin: --origin <url> or --origin doc:<name>`.

Fix: point `bilbo remember` at a folder or file a kind claims, or give a saved page its `--origin`. [Detection](reference/commands.md#detection) says which files each kind claims.

### A file is refused

bilbo names the file with its reason and the run goes on:

```console
$ bilbo remember /home/me/inbox
bilbo: refused /home/me/inbox/broken.md: not UTF-8 (byte 7)
new 1, appended 0, new generation 0, unchanged 0, refused 1
records 6, raw bytes 126, stored bytes 428
```

Cause: a Markdown file that is not UTF-8 is refused. The run exits 1 when a file was refused.

Fix: save the file as UTF-8, then run the command again. Another refusal names its own reason: [Outcomes](reference/commands.md#outcomes) lists the outcomes of a file.

A conversation file is refused whole for one bad line, and the message names the line and the field:

```text
bilbo: refused /home/me/conversations/horta.bilbo-conversation.jsonl: line 3: at has no zone
```

Fix: correct the program that writes the file. Until then `recall` answers from the version kept before, and the timer's log gets the line at each run. [What bilbo refuses](reference/conversation-files.md#what-bilbo-refuses) has the list.

### Refresh says another bilbo is writing the store

bilbo says `another bilbo is writing the store; requested another pass over the follows`.

Cause: another bilbo holds the store. This is not an error: the writer runs the pass for you, and `refresh` exits 0.

Fix: none is needed. [Two runs at once](reference/commands.md#two-runs-at-once) has the rule.

### A deleted note is still found

Cause: only a pass over the follows looks for a file that is gone. A follow withdraws only when it kept or found unchanged at least one of its files in that pass, so the last note a follow shows stays in `recall` when you delete it, "unless a follow above it still shows a file".

Fix: run `bilbo forget <ref>` ([Choose what bilbo keeps](guides/keeping.md#take-something-out-of-recall)). When a whole folder was emptied or moved, [one file put back](#recall-still-gives-notes-of-an-empty-or-missing-folder) takes out all of its old notes at once. [A file that is gone](reference/commands.md#a-file-that-is-gone) has the rule.

### Recall still gives notes of an empty or missing folder

A pass over the follows says it after the line of the follow:

```console
$ bilbo refresh
bilbo: nothing to keep: markdown claims no file under /home/me/notes
bilbo: recall still gives 2 entries whose file is gone from /home/me/notes; a follow that keeps no file withdraws nothing
new 0, appended 0, new generation 0, unchanged 0, refused 0
records 0, raw bytes 0, stored bytes 0
```

Cause: every note of a followed Markdown folder was moved or deleted, or the folder itself is not there. A folder on a disk that is not mounted looks the same, so bilbo withdraws nothing: the old notes stay in `recall` and can rank above the newer copies you keep elsewhere.

Fix: when the disk is only not mounted, mount it, and do nothing else. When the notes are gone for good, take them out in one of two ways:

- **All of them:** put one Markdown file in the folder, which you make again if it is missing, and run `bilbo refresh`. The follow then shows a file, so the pass withdraws each note whose file is gone. Leave the file there: it is kept as a note.
- **One of them:** run `bilbo forget <ref>`, with what comes before the `#` in the ref of its `recall` hit. For a follow of one file, use this way.

The line is missing when the path of the follow goes through a link that leads nowhere, such as a link to a disk that is not mounted: bilbo cannot tell where the notes were, and says only `skipped`.

Taking the follow out of the config file takes no note out of `recall`: it only ends the line. [A file that is gone](reference/commands.md#a-file-that-is-gone) has the rule.

## Search

### Nothing is kept yet

```text
bilbo: nothing is kept yet; bilbo remember keeps a file or a note, and bilbo refresh keeps every follow
```

Cause: no bilbo has written the store from this state folder, and the store holds no entry. `recall` exits 1.

Fix: keep something with `bilbo remember` or `bilbo refresh`. [Searching while bilbo writes](reference/commands.md#searching-while-bilbo-writes) says when `recall` says it.

### Nothing matched

bilbo says `nothing matched` and exits 1.

Cause: the search found no hit, or an `--in` scope named no entry, where nothing is ranked.

Fix: read the lines above it on standard error first, since a line there can say why: an `--in` value that names no entry, or a line about the index. When none does, ask again in the words the text would hold ([Search with recall](guides/recall.md#ask-in-the-words-the-text-holds)).

### Recall or read says another bilbo is writing the store

bilbo says `another bilbo is writing the store`.

Cause: a bilbo that writes the store held it for longer than `store.wait`, 10 seconds by default, and `recall` or `read` gave up. It exits 1, as `nothing matched` does: read standard error to tell them apart ([Agents with no plugin](guides/no-plugin.md#search-and-keep-standard-error)).

Fix: run the command again.

### The index is behind the store

bilbo says `the index is behind the store by <n> entries; bilbo refresh brings it up to date`. Hits can still come with it.

Cause: the store changed since the index was made, by new entries or changed ones.

Fix: run `bilbo refresh`. [When the index is behind](reference/commands.md#when-the-index-is-behind) says the other two lines.

### There is no search index, or it was made by another bilbo

bilbo says `the store has no search index bilbo can use; bilbo reindex makes it` or `the search index was made with other settings or by another bilbo; bilbo reindex makes it again`.

Cause: the cache folder holds no index of this store, or one made by another bilbo or with other settings.

Fix: run `bilbo reindex`. [reindex](reference/commands.md#reindex) says what it makes.

### A value of --in names no entry

bilbo says `--in '<value>' names no entry`, and the search goes on with the other values.

Cause: the value matched no entry. When no value names an entry, nothing is searched and `recall` says `nothing matched`.

Fix: check the value. For a file's path, see [Agents with no plugin](guides/no-plugin.md#check-that-a-file-is-kept).

### There is no --limit

`recall` has no `--limit`:

```console
$ bilbo recall --limit 3 glass
bilbo: unknown option '--limit'
bilbo: usage: bilbo recall <query>... [--in <label>]... [--kind <kind>]...
bilbo:        [--budget <tokens>] [--page <n>]
bilbo: see 'bilbo recall --help'
```

Cause: `recall` bounds its answer by tokens and pages it.

Fix: use `--budget <tokens>` for the room of the chunks and `--page <n>` for the next page. [recall](reference/commands.md#recall) has both, in its sections The budget and Pages.

## The first prompt lists nothing

A hook runs `bilbo digest` when you send a prompt, and it lists only at a session's first prompt. A person does not see a hook's standard error, but `digest.log` in the state folder, unless `digest.log.enabled` is `false`, has a line for a run that reaches the state folder, and its third field says which case it was: `listed`, `nothing`, `floor`, `later`, `input`, `unmarked`, `busy`, `no-index`, `other-manifest`, `withheld` or `failed`.

These are the causes of a list that does not come:

- It was not the session's first prompt. A session is marked at its first prompt, and every later prompt of that session prints nothing.
- No entry reached its list's floor. `digest.log` says `floor` with the scores where logging is on.
- bilbo was writing the store for longer than `digest.wait`, and it said `another bilbo is writing the store`.
- The hook's input was no prompt: the line says `input`, and standard error says why.
- The hook found no `bilbo` on the harness's `PATH`. It then exits 0 with no line and no log.
- A list is turned off with `digest.<kind>.most = 0`.

`bilbo digest` exits 0 whenever it runs: the reference row for 0 says `always`. A hook that finds no `bilbo` exits 0 too. A harness can also stop the hook at its timeout, at any point of the run, and then bilbo did not end by itself.

When the lists are longer than a harness's cap, the harness hands the agent a file's path in place of them, That is a list that was too long, not a list that is missing. [The digest](reference/commands.md#digest) has each rule.

## AI notes

### Derive is off

```text
bilbo: derive is off: derive.enabled is false
```

Cause: `derive` sends nothing while `derive.enabled` is false, `llm.provider` is empty, or `derive.all` and `derive.in` are both empty.

Fix: `bilbo derive --dry-run` says each reason:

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

It is off unless you turn it on, with `bilbo setup --ask` or by setting the keys yourself, and turning it on lets bilbo send text of your finished sessions to the provider you choose. [AI notes](guides/ai-notes.md) says what is sent.

### A timer's run has no key

Cause: a timer's run has no shell environment, so a variable your shell sets is not there.

Fix: give the key through `key_command`, with the program's full path, as setup does for a key you type there ([The API key](reference/commands.md#the-api-key)).

### The provider is busy

bilbo says `the provider is busy: <what>; gave up after attempt <n>`, or `the provider is busy: <what>; the next attempt would wait <wait>, more than derive.retry_limit`, and the run exits 1.

Cause: the provider was busy, limited the rate, had an error of its own or could not be reached, and stayed so through `derive.retries` retries, or the next wait would be over `derive.retry_limit`. With the tool claude a 429 is read as a limit of the rate: the tool's reply does not say when it is a spend limit. A run can have up to `derive.at_once` calls out at once, 4 by default. Nothing is charged.

Fix: none is needed for a limit that passes: the next run asks again, the timer's among them. When it comes back at every run, lower `derive.at_once`, to 1 for one call at a time, or raise `derive.retry_wait`. [Several calls at once](reference/commands.md#several-calls-at-once) and [When a call does not give notes](reference/commands.md#when-a-call-does-not-give-notes) have the rules.

## Output

### Output differs between a terminal and a pipe

Cause: this is by design. At a terminal a result is drawn for a person, and a pipe and a file get the piped form.

Fix: none is needed. [At a terminal](reference/commands.md#at-a-terminal) says what changes.

### An agent gets the piped form on a terminal

Cause: when `AI_AGENT`, `CLAUDE_CODE_CHILD_SESSION`, `CODEX_THREAD_ID`, `CODEX_CI` or `ANTIGRAVITY_AGENT` is set and not empty, bilbo takes an agent to be running it and prints the plain view on a terminal too.

Fix: unset the variable if a person is the one reading. [Configuration](reference/configuration.md#terminal-view) lists them.
