# Output

Read this page before adding or changing a line a verb prints. It says how bilbo writes to a terminal and to a pipe, which module holds each rule, and what the guard checks. What each verb prints is in [Commands](reference/commands.md).

## Two looks

A stream is written one of two ways.

- **The plain view** goes to a pipe, a file and an agent. Every diagnostic line starts with `bilbo: `, a result is the bytes each verb's "Output" gives, and nothing is coloured or drawn.
- **The human view** goes to a person's terminal. A diagnostic keeps its words and takes a mark in place of `bilbo: `; a result is drawn for a person; a path under the home folder starts at `~`; messages and summaries wrap at the window.

Each stream is judged alone. `bilbo recall x | less` paints standard error and leaves standard output plain. A person is a stream that is a terminal when none of `AI_AGENT`, `CLAUDE_CODE_CHILD_SESSION`, `CODEX_THREAD_ID`, `CODEX_CI` and `ANTIGRAVITY_AGENT` is set and not empty. An agent's terminal gets the plain view, with a control character of kept text or of a file's name shown escaped, which is not byte for byte a pipe's.

Three things are decided apart ([Terminal view](reference/configuration.md#terminal-view)):

- **Paint**, the colour codes of the palette below, is off when `NO_COLOR` is set and not empty, when `CLICOLOR` is `0`, or when `TERM` is unset, empty or `dumb`. The layout and the marks stay.
- **Redraw**, the cursor and erase codes of the rail and of the spinner, needs one device at standard input and standard error, a `TERM` that draws and no agent's marker. It is used also when paint is off.
- **Unicode** is on for macOS and, elsewhere, when the first of `LC_ALL`, `LC_CTYPE` and `LANG` that is set and not empty names a UTF-8 codeset. Otherwise the marks have an ASCII form.

## The palette

A view names a role, never a tone. `console/theme.rs` holds the tones and the roles, and `paint` is the one painter. Eight tones, each with one meaning.

| Tone | Its one meaning | Roles that take it |
|---|---|---|
| bold | the name of the thing | a help heading, a ref, a tag or an id that leads a row, a table's first column |
| dim | second in importance, or settled | a detail line (not a literal), `usage:` forms, the metadata of a row that asks for nothing, `more:` and `end:` leads, the `◇` and `○` marks, an answered block of the rail |
| cyan | your turn | a command to type, a key name in a hint, the open question and its bar, the `+` of the row that takes a path |
| green | yes: done, or chosen | the `◆` mark, a checked box, a chosen option |
| yellow | needs your attention | the `▲` mark, the head of a refusal on the rail, the word of a table's row that says what needs it |
| red | failed | the `■` mark, a stopped rail |
| blue | a note | the `●` mark alone |
| magenta | working | the spinner's frame alone |

No other tone: no bright colour, no 256-colour, no background, no underline, no italic. A colour sits on a mark or on a word that says the same in letters, so a view without colour loses nothing. A table's row that holds a yellow word dims nothing: what stands beside the word says what to do about it. A style is closed on the line where it opened.

## The marks and what takes which

A mark is the first glyph of a line, then two spaces. Ask what the person would say happened.

| Glyph | ASCII | Colour | Meaning |
|---|---|---|---|
| `■` | `x` | red | it failed: the run stopped, or did not do what was asked |
| `▲` | `!` | yellow | it ran, and something needs your attention |
| `◆` | `*` | green | done: bilbo changed something |
| `◇` | `o` | dim | nothing to do: it was already so |
| `○` | `-` | dim | nothing there: nothing matched, nothing to act on |
| `●` | `i` | blue | a note beside the result, or while bilbo works |
| `◒ ◐ ◓ ◑` | `\| / - \` | magenta | working: the spinner's frame, erased when the work ends; it goes with no exit code |

A summary takes the first of these that is true, whatever the exit code: `▲` when anything was refused or failed or needs attention (a line the run says with its result carries `▲` or `■`, a row of its result holds a word in the attention role, which is yellow where paint is on, or the close was refused or failed); `◆` when the run changed what the summary is about; `◇` when it looked and changed nothing; `○` when it had nothing to look at. `■` is never a summary's mark. The first line of a summary says what changed, or, for a run that only reads, how much it checked, and never begins `nothing` or `wrote no` beside `◆`. The exit code is the verb's and is never read off a mark; `digest` exits 0 whatever it says.

What takes which mark, by verb. A line beside a result takes its own mark by what it says, not the result's, and a fact that is so by design is `●`.

| Verb | Outcome | Mark |
|---|---|---|
| any | a usage error, a config error, a store or index failure | `■` on standard error (exit 2, 2, 1); `digest` exits 0 whatever it says |
| `remember`, `refresh` | the summary: trouble (a file refused, a follow that could not be planned or saved, a follow saved whose folder could not be synced, a close refused or failed) | `▲`, whatever its words (`▲  nothing to keep` for a pass that claimed nothing after its plan failed) |
| | the summary: no trouble and entries kept or updated | `◆` |
| | the summary: no trouble, files claimed and none changed | `◇  nothing new to remember` |
| | the summary: no trouble, a pass that claimed nothing | `○  nothing to keep` (a pass with trouble, such as a failed plan, is `▲` first) |
| | a run by hand that claimed nothing | no summary; `▲  nothing to keep: no kind claims a file under <path>` on standard error, exit 1 |
| | a follow saved beside an unchanged target | the summary stays `◇  nothing new to remember`; `◆  saved the follow in <path>` is its own line, and does not move the summary's mark |
| | a follow saved whose folder could not be synced | `▲` on its own line, and the summary is `▲`; the exit code stays the run's own |
| | a target that names a kind and no file of that kind is under it | `▲  nothing to keep: <kind> claims no file under <path>` by hand, exit 1; `○` for a follow of a pass |
| | a pass whose follow's folder is not there | `○  skipped <path>: no such file or folder`, a note of the pass, exit 0 |
| | a pass whose follow kept no file, with entries under it whose files are gone | `●  recall still gives <n> entries whose file is gone from <path>; a follow that keeps no file withdraws nothing`, beside the follow's own line, exit 0 |
| | files a rule of `exclude` names, and a rule path that is not there | `●  excluded <path>: <why>`, or `●  excluded <n> files: <why>`, one line a rule, and `●  exclude names <path>: <reason>` |
| | a run by hand in which `exclude` left out everything claimed | `▲  nothing to keep: exclude leaves out <path>`, or `... every file under <folder>`, exit 1 |
| | an entry a pass forgot under `exclude` | `●  forgot <path>: <why>`, with the command that keeps it again or prints what it held; it counts among the updated entries |
| | a rule that is or holds a followed path | `■  exclude names the path <rule>, which is or holds the followed <follow>: take one of the two out of the config`, exit 1 |
| | a rule that is or holds a default follow | `■  exclude names the path <rule>, which is or holds the default follow <follow>: declare your follows with a [[follow]] list in the config, which replaces the default ones`, exit 1 |
| | a follow a rule names, which `--follow` does not save | `▲  not saved as a follow: exclude names the path <rule>, which is or holds <target>` |
| | an entry the pass could not ask `exclude` about | `▲  cannot ask exclude of entry <id>: <reason>` |
| | a target that cannot be read | `■  cannot read <path>: <reason>`, exit 1 |
| | a file refused | `▲  refused <path>: <reason>` |
| | a page kept (a URL, or a saved file with `--origin`) | the summary of an entry kept, `◆  remembered 1 entry`, with the line that says it was kept as a note, `●  kept <origin> as <id>`; `▲` when the run warned of its title or its headings, or the pair a keep of lines used could not be removed |
| | a page whose text is the entry's already | `◇  nothing new to remember`, with `●  <origin> is already kept as <id>: its text is the same` |
| | a page the run could not keep (over `pages.size`, a media type bilbo does not take, a coding it does not undo, no text, an id another entry holds) | `▲  nothing new to remember` with `1 refused`, then `▲  refused <origin>: <reason>`, exit 1 |
| | a page that could not be fetched or read, or whose PDF program failed | `■  cannot fetch <url>: <reason>`, `■  cannot read <path>: <reason>` or `■  cannot read <origin>: it is a PDF and <reason>`, exit 1, no summary |
| | a look | no summary: the four facts of a fact list (`capture:`, `read as:`, `title:`, `lines:`) and the look's warnings, each `▲`; exit 0 |
| | a capture that cannot be kept (named without `--lines`, old, gone, altered, not a capture's name, past its last line) | `■  <what the capture needs next>`, exit 1; the pair stays, but for three rows the reference names: an old look and a text the look did not write remove the pair, and a capture that is gone removes its record |
| | a redirect followed, or `--columns` on a file that is no PDF | `●  redirected <url>: the answer came from <final url>`, `▲  --columns changed nothing: <origin> is not a PDF` |
| `reindex` | entries indexed and no trouble / none indexed | `◆` / `○` (`nothing to index`) |
| | an entry failed, or the close refused or failed | `▲` |
| `derive` | a write (notes, summaries, retired summaries, tagged entries) and no trouble | `◆` |
| | no write and no trouble | `◇` |
| | a call refused or failed, the run ended early, a replay dropped work or stopped part way, calls not logged, a close refused or failed | `▲`, and the exit code is the run's own (0 when only the log failed) |
| | derive is off | `○  derive is off: <why>` |
| | a ref on the command line that `exclude` names | `▲  <ref> is left out by exclude` |
| | a ref on the command line whose file is gone or cannot be read while a rule is set | `▲  <ref> is not sent: exclude cannot be asked, since its file is gone or cannot be read` |
| | an answer dropped at the replay because `exclude` now leaves its entry out | `▲  dropped a run kept for <id>: exclude leaves it out`, or `... exclude cannot be asked, since its file is gone or cannot be read`, and the same with `the tags kept` and `the summary kept` |
| `forget` | something forgotten / only what belonged / nothing new | `◆` / `◆` / `◇`; `▲` after a close refused or failed |
| `tag` | tags changed / nothing changed | `◆` / `◇`; `▲` after a close refused or failed |
| | no tag in the store | `○  no entry carries a tag`, exit 0 |
| `recall` | a search with no hit | `○  nothing matched`, exit 1 |
| | a page after the last | `○  nothing on page <n>: the list ended on page <m>`, exit 1 |
| `read` | a ref that names nothing | `■`, exit 1 |
| `cite` | the summary: a row holds a word in the attention role, which every verdict but `ok` takes, a passing `elsewhere` too | `▲`, with paint on or off; the exit code is the verdicts': 1 when a citation fails, 0 with `elsewhere` alone |
| | the summary: each citation is `ok` | `◇` |
| | a `bilbo:<entry>` with no quote after it | `●  <file>:<n>: no quote after bilbo:<entry>; it was not checked` on standard error, with `line <n>:` in place of `<file>:<n>:` for a draft from standard input; the summary's mark and the exit code stay |
| | a draft with nothing to check | `▲  nothing to check: the draft is empty` when it holds only white space, else `▲  nothing to check: the draft holds no citation`, on standard error, exit 1 |
| | a draft that cannot be read | `■  cannot read <path>: <reason>`, or `■  cannot read standard input: <reason>`, on standard error, exit 1 |
| | a draft that is not UTF-8 | `■  refused <path>: not UTF-8 (byte N)`, or `■  refused the draft: it is not UTF-8` from standard input, exit 1 |
| `config set` | a key written | `◆  set <key> in <path>` |
| `setup` | a step in place, kept ones too | `◆` in the report |
| | a step left out | `○` in the report |
| | a step that failed | `■` in the report |

By hand or a pass: `remember` asked to keep a folder that holds nothing says `▲` and exits 1, since the person named something. A pass that finds nothing says `○` and exits 0 when it had no trouble; a pass whose follow plan failed, with nothing claimed, says `▲  nothing to keep` and exits 1 when the pass reaches its summary; a `refresh` that finds another writer asks for another pass and exits 0 with no summary.

The rail, which only questions use, has its own closed set: `◈` (cyan) the open question, `◇` (dim) an answered one, `◉` and `○` a chosen and an unchosen option, `◼` and `◻` a checked and an unchecked box, `+` (cyan) the row that takes a new line of text, and the frame `┌ │ └ ├ ╮ ╯ ─` in the block's state: dim settled, cyan your turn, yellow refused, red stopped. Some glyphs are shared on purpose: `○` is "nothing there" for an unchosen option, a step left out and an empty result; `◇` is "settled" for an answered question and a run with nothing to change; cyan is "your turn" for a command, a key and the open question. In ASCII the place tells them apart, since a mark is the first character of a line and two spaces follow it.

## The seven families

Every line a verb prints belongs to one family. A new verb picks one, or one for each part of its result: `cite` prints a table, then a summary.

| Family | Shape | Module | Used by |
|---|---|---|---|
| Message | mark, two spaces, text; later lines and details indented three; a detail is one of three: dim words, a command with its lead (`see` dim, the command cyan, as in `see bilbo help …`), or a literal, which is painted nothing | `console/message.rs` | every diagnostic, a usage error, every notice |
| Summary | a message whose first line says what the run did and whose detail lines are its counts; a zero count and an empty line are left out, and a measure line is there only when its condition holds and then whole, a zero as `0 bytes` or `0.0s`: `remember` and `refresh` need records kept, `reindex` always shows its measure (`0 bytes index in 0.0s` too), `derive` needs at least one call | `console/summary.rs` | `remember`, `refresh`, `reindex`, `derive`, `forget`, `tag --add` and `--remove`, the counts of `cite` |
| Records | what an agent reads back; the terminal renderer adds no wrap, cut or shortening of its own (a verb's own rules, `read --budget` among them, can cut a record before the view gets it) | `console/body.rs` and each verb | `recall`'s hits, `read`, `digest`'s lists |
| Table | rows of columns two spaces apart, the first column bold as the row's name, numbers right-aligned, a name that is a number too, no header, nothing cut | `console/table.rs` | `tag`'s listings, the rows of `derive --dry-run`, the rows of `cite` |
| Fact list | a dim key ending in `:`, then the value | `console/facts.rs` | `read`'s metadata, `derive --dry-run`, the four facts of a `remember --look` |
| Question | the rail, at most 80 columns | `console/frame.rs` | `bilbo setup`, the prompt of a bare `bilbo remember` |
| Help page | at most 30 lines (21 for the overview), its sections in order | `help/page.rs` | `--help` |

`config`'s listing, setup's report and `setup --remove`'s rows keep their own forms. Progress is not output: it is one line, a spinner frame and what bilbo is doing, redrawn in place and erased when the work ends (see [Progress](#progress)).

## The words

Off the rail:

- A line starts lowercase unless its first word is a name (an id, a key, a path, a flag, a tag). It has no closing period. A second clause follows `;`, a reason follows `:`.
- Past tense for what the run did, present for what is so. bilbo is `bilbo`, never "I" or "we"; the person is addressed only by an imperative.
- What the person typed, quoted back in a newly written sentence, is in `'…'`; a key, a flag and a tag are written as they are typed. A sentence that was already piped keeps its spelling: a TOML value as TOML writes it (`got "lots"`), an unknown key in quotes (`unknown key 'recall.nope'`), a short id bare.
- One wording for one outcome: `nothing to keep`, `nothing new to remember`, `nothing matched` and `nothing is kept yet` each name one outcome and have no variant. `nothing to check: the draft is empty` and `nothing to check: the draft holds no citation` are two outcomes, each said by its whole sentence. A line has the same words in a pipe and at a terminal: a person's line swaps `bilbo: ` for a mark. So a change to a message's text is a change of piped bytes.
- A command to type inside a message is written whole, starting at `bilbo`, with real values where the run has them. At a terminal it is cyan. A usage form, the name of a bilbo that is running (`another bilbo derive is running`) and a `bilbo ...` inside kept text are not such commands.
- An error of the system is said in words: `no such file or folder`, `permission denied`, `it is a folder`, `the disk is full`. Never the system's sentence and never `(os error N)`. A failure bilbo has no words for is said as the system says it, with the first letter of its sentence in lowercase and without the number (`(os error N)`), and nothing else of it changed. An error with no system code keeps its own words. The words around the reason stay as they were, and so does a path.
- A store that holds no entry has its own words only when the store itself answers that it holds none, and only on the path that already says nothing was found: `read`, `forget` and `tag` end their sentence `: nothing is kept yet`, and `cite` the detail of a row that begins `no entry`; `recall` says `nothing is kept yet; bilbo remember keeps a file or a note, and bilbo refresh keeps every follow` when its search was withheld because no bilbo has written the store from this state folder; `reindex` says `nothing to index: nothing is kept yet` to a person when the store, asked while the run held it, holds none, the run indexed none, the follows run again at its close kept none and the close was neither refused nor failed. `recall` says `nothing matched` when its search found no hit: an empty store included, and an `--in` scope that names no entry, where nothing is ranked. A page past the end says `nothing on page <n>: the list ended on page <m>`, both for a page past the end of a list that has hits and for `--page 2` of a query with no hits (the list ended on page 1). A store whose `store.lock` is gone has its search withheld even with an index on disk, and says none of these. `no store at <root>`, the protection sentence of a populated store without its lock, and `nothing matched` never gain a word.

On the rail, sentences have a capital and a period, and a question ends in `?`. An answer folded under its question and a sentence of setup's report start with a capital and take no period. Setup's report and `setup --remove`'s rows keep their approved forms. The last line of a record (`more:`, `end:`, `cut:`) belongs to the records family and says `more: the same command with --page <n>` when the command cannot be written as it was typed.

## The text rules

`console/text.rs` has one function for each rule. A view calls them and formats none of these itself.

| Thing | Rule | Function |
|---|---|---|
| A count | grouped by thousands with `,`, the noun singular for 1: `1 entry`, `1,412 entries` | `count`, `noun`, `group` |
| A size | bytes under 1,024 by the count rule; from there `KiB`, `MiB` or `GiB`, rounded, one decimal under 10 | `size` |
| A span bilbo measured | milliseconds in; one decimal under 10 seconds, whole seconds under a minute, two units from a minute, rounded down; a span of zero is printed (`0.0s`) | `span` |
| The home folder | a path under the home folder is written from `~` where it starts the text or follows a space or `(`, and never inside quotes | `home`, `home_path` |
| Width | a message and a summary wrap by words at the window, a wrapped line indented three; a run with no space, a quoted run, a command and a piece of data are one word each and are never broken | `wrap` |
| A time | `YYYY-MM-DD HH:MM UTC`, the same to a pipe and to a person | `console/time.rs` |

Only the rail and the spinner cut a line, with `…`, since a redrawn line must stay one line. Messages and summaries wrap at the window. The terminal view adds no cut or wrap of its own to a record (a hit, a page, a row of the digest): a verb's own rules can cut one (`recall`'s budget writes `cut` in the hit's header; `read --budget` ends a page with its trailer line) or shorten a field (`digest.note.width`), and what a person may copy is otherwise whole. A value a person would type back (a key's value, an id, a record number) is bare. The plain view keeps what it printed before: `seconds 48`, `milliseconds 790`, whole numbers.

A capture label, an id and a value from outside are pieces of data in a message: never shortened at the home folder, never broken by a wrap. A line of TOML to add by hand is a literal: never wrapped, never shortened, escaped as TOML, and painted nothing, since it is the one thing the reader came to copy.

## The levels and their order

| What | To a pipe, a file or an agent | To a person |
|---|---|---|
| The result | standard output, the plain bytes | standard output, the human view |
| An error, a warning, a note that belongs to the result | standard error, `bilbo: <text>` | standard error, `<mark>  <text>` |
| A notice while bilbo works | standard error, `bilbo: <text>`, at once | standard error, `<mark>  <text>`, at once, above the spinner when one runs; the mark is the notice's own (`●` for waiting and for a rebuilt catalog, `▲` for the repair of a torn tail), its path shortened at the home folder and its line wrapped |
| Progress | nothing | standard error, one line, erased |

A notice is written when it happens. When standard output is a person's terminal the result comes first, then the diagnostics; when it is not, the diagnostics come first, then the result. Among diagnostics the order is the verb's own. To a pipe there is no level word: the exit code says whether the run failed.

## Progress

A long run shows one line on standard error: `looking for files under <path>`, `looking for files in <n> follows`, `keeping <n> files`, `indexing: <n> chunks`, `rebuilding the catalog`, `writing what an earlier run left`, `planning`, `asking the model: <n> calls made` (while `derive.at_once` is over 1, `asking the model: <n> calls made, <k> out`, and `asking the model: <k> out` before a call has returned), `writing what came back`. Only `remember <file|folder>`, a page of `remember` (`fetching <url>`, `reading the PDF`; a keep of a capture's lines shows the index's line alone), `refresh`, `reindex` and `derive` show it, and only to a person: standard input and standard error are one terminal, `TERM` can draw and no agent runs bilbo. It appears after `terminal.spin_after` and is erased when the run ends by itself: a Ctrl-C ends it differently (see the limits). A file chosen at the bare `remember` prompt starts its progress after the rail has closed, so the time spent answering does not count toward the wait. `derive --dry-run` shows only `planning`. A `bilbo setup` that asks its questions shows what it is doing at once, with no wait, and steps that belong together can share a line. A count is redrawn at most once every `terminal.spin`.

`console/progress.rs` owns it. It is also the sink for a notice a verb says while it runs: the spinner stops, the notice is written, the spinner starts again. A run with no terminal computes none of the text it would draw. The count of chunks is taken at the index and starts again at each index update; the count of calls is taken at the model, or, while `derive.at_once` is over 1, where a call that came back is handed to the engine; the calls out are told there and where a call starts; it counts each call that returned, a retry too, and no entry passed over and no summary retired, which ask no model.

## How to add a verb's view

1. Pick the family. Give the verb a `view.rs` with a pure function from the run's outcome to the lines; `mod.rs` hands it to `Outcome` beside the plain text.
2. Name a role for each tone and call the text rules. Do not write an escape, a plural or a width by hand: the layout test bans an escape outside `console/theme.rs`.
3. Choose the mark by what happened, in the order above.
4. Write a baseline `<name>.human.ansi`, and the plain one, `<name>.txt`, in `apps/cli/tests/snapshots/`, and list the first in `apps/cli/tests/look.rs` with its family and width. A baseline that shows a text from outside names it there as data. No view has an ASCII baseline: `each_mark_has_an_ascii_form` of `console/message.rs` holds the marks' ASCII forms once.
5. A command in a message is a piece of its own, never words: only a piece is cyan.

## What the guard holds and what it cannot see

`apps/cli/tests/look.rs`, part of `//apps/cli:snapshot`, reads every `.human.ansi` baseline, and what it checks depends on the baseline's family, which its list gives with the width the baseline was drawn at:

| Family of the baseline | What is checked |
|---|---|
| message, summary (a verb's result and its diagnostics) | every escape is the palette's and no style is open at a line's end; a mark has exactly two spaces after it and a detail three; each mark has its colour and each colour its roles; a command in a message is cyan and starts at `bilbo`; a line fits the width; off the rail no message starts with a capital or ends in a period bilbo wrote; no `1` stands before a plural noun and `(os error` appears nowhere; no `◆` line begins with `nothing` or `wrote no` |
| table, fact list | the escapes and closed styles, each leading glyph's colour, each colour's roles, and no `1` before a plural noun; in a table's row a yellow run that is not the leading glyph is whole lowercase words after the row's first character that is no space, and its row dims nothing; the digits that lead consecutive rows are bold and end at one column. A table's bytes mark no cell: the unit tests of `console/table.rs` and of the views that draw a table hold together how each role is painted and aligned and that no padding is painted, and a view's own test holds the bytes of whole rows whose cells differ in width |
| rail (setup's screens, the prompt of a bare `remember`) | the escapes and closed styles, the colours of the frame, the marks and the controls, each row's kind read from where it stands in the frame (in a folder list the last row is the add row, drawn dim at rest, with a cyan `+` while typed and a yellow `▲` when refused, and every row above it is a checkbox; in a tool list every row is a checkbox), the keys line, and a line of at most 80 columns |
| setup's report | the escapes and closed styles, each mark's and label's colour, the label column, `bilbo` commands cyan, no `1` before a plural noun |
| `config`'s listing | the escapes and closed styles, and that only the origin is dim |
| mixed (the dry run of `derive`: messages, facts and tables; `cite`'s result: a table, then messages) | each section read by its own words: a line led by a mark and the lines under it are a message and get the message checks; a line that is one word and a colon is a heading and must be bold; a line of one to three lowercase words and a colon is a fact and its key must be dim; every other line is a table's row |
| records (`recall`, `read`, `digest`), `setup --remove`'s rows, help pages | the escapes and closed styles only: their text is not bilbo's to judge, and help has its own guard |

Text that comes from outside is named in the list as data: inside it the guard does not ask for a plural or a command's colour, a line that is one such text is one word to the width rule, and the end of a line inside it is not read for a period. The check of an initial capital is the exception: it reads the first word of a message whatever the list names, so a registered first word does not escape it. A baseline that ends in literal lines (the two remedies of a refused follow) is named as such, with the number of its last lines that are literal: they are unpainted, data whole, never wrapped, and a path shown like `/notes/a (os error 2).md` is registered data, not a raw system error. Every listed view has its baseline and every baseline is listed.

It cannot see an outcome with no baseline, a mark or a yellow word that is well painted and wrong for its outcome, a sentence that is lowercase and badly worded, a plural the baselines never show at 1, or the spinner, which leaves no line (`console/progress.rs`'s unit tests and the pty tests of `tests/e2e/cli/tty.rs` hold it). Those are review's, with the outcomes above as the list to hold a change against.

## Why it is so

- **Setup stays the one wizard.** bilbo draws the rail and speaks in sentences only when it asks. Everything else is a mark and a line, which reads the same to a pipe and to a person and lets one outcome have one wording. It is also what an error message is expected to look like in Rust: lowercase and without a closing period.
- **The prompt of a bare `remember` is on the rail.** With the rail meaning "a question", a question off it would break the rule that tells the two families apart. It closes its session before anything is kept or read. Keys the prompt had already read when a question was answered are dropped: type the note after the line that asks for it.
- **Two more marks, `◇` and `○`.** They are setup's own glyphs with setup's meanings, so the wizard and the verbs agree, and a shape beside the colour lets a view without colour be read.
- **A spinner with the phase, and a count where a port gives one.** A `reindex` or a `derive` can last minutes and said nothing a person could tell from a hang. The count comes from ports the verbs are already handed, so no library learns about a terminal.
- **This page, with a guard.** One meaning is held everywhere only if it is written once and checked against every baseline.
- **Three things of the rail changed** so that every glyph has one colour and one meaning: `◈` in place of `◆` for the open question, `◉` in place of `●` for a chosen option, and the `Setup will` box's `◇` from green to dim. The unchosen `○` was already so.

## Limits

Things the rules above do not reach:

- **clap's own sentences.** When clap's error is one bilbo does not word itself, the reason is clap's sentence, and a value inside it is in words as clap wrote it.
- **A library's sentence with a quoted value.** A ref's parse error, an unknown kind of `remember`, and a settings fault for a typed path come from a library as one text. A value in it that holds an apostrophe followed by a space is not read as one run by the home rule or the wrap.
- **A label inside a library's one text.** A capture label inside the catalog's damage report, or inside the refusal of a typed note for an id already held, is shown as words, not as data: it can be shortened at the home folder or broken by a wrap.
- **A seal that fails after the commit.** The store commits a capture and then seals; when the seal fails it hands back an error with no write, so no line says the write happened. The error is said alone, to a pipe and to a person.
- **One file's partial write.** A file whose capture was written and whose next operation failed is named by the failure's line, and the summary counts the files whose keep finished.
- **A follow whose path is not UTF-8.** TOML cannot hold it, so the lines of the refusal name it with U+FFFD, in a pipe as at a terminal.
- **The invitation to end a note.** `Type the note, then Ctrl-D on a line of its own.` says Ctrl-D whatever end-of-input key the terminal was given. After the prompt closes, the terminal is in the mode it was found in, whatever key that mode ends input with.
- **Width is counted in characters, not columns.** A wide character can push a wrapped line past the window; the terminal then wraps it.
- **The home folder named alone right before `,`, `;` or `)`** is not shortened.
- **A Ctrl-C under a spinner** kills the run by the signal with its last frame left on the line and `^C` after it, and no line feed, since bilbo takes no signal. The shell's prompt then starts on that line unless the shell moves it (zsh does, bash does not).
- **A terminal its person stopped with Ctrl-S** blocks every program that writes to it. A run with progress waits for the terminal to be resumed before it erases its last frame and ends.
