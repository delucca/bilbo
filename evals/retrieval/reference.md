# Retrieval reference

How to run the eval, what it scored, and how each arm's store was built and is searched.
Start with the [overview](README.md) for a short introduction, or go to the [scoreboard](#scoreboard).

- [Prerequisites](#prerequisites)
- [The shell](#the-shell)
- [The data](#the-data)
- [The corpus](#the-corpus)
- [The stores](#the-stores)
  - [mem0](#mem0)
  - [dense](#dense)
  - [bm25](#bm25)
  - [bilbo](#bilbo)
    - [bilbo's rows](#bilbos-rows)
  - [graphiti](#graphiti)
  - [ai-memory](#ai-memory)
  - [hindsight](#hindsight)
  - [claude-mem](#claude-mem)
  - [mempalace](#mempalace)
  - [auto-memory](#auto-memory)
- [The questions](#the-questions)
- [Running the eval](#running-the-eval)
- [Results](#results)
  - [Scoreboard](#scoreboard)
  - [The judge](#the-judge)
  - [bilbo at its own answer size](#bilbo-at-its-own-answer-size)
  - [Paired differences](#paired-differences)
  - [History](#history)
  - [Query variation](#query-variation)
  - [The read rules against a real agent](#the-read-rules-against-a-real-agent)
  - [Caveats](#caveats)
- [Publishing](#publishing)
- [Credits](#credits)

## Prerequisites

- [Nix](https://nixos.org/download) with flakes enabled.
- To build, check or search a store: [Docker](https://docs.docker.com/get-started/get-docker/). The shell pins the
  client, Compose and buildx; the engine is yours. A buildx installed by Docker Desktop or OrbStack takes precedence.
- To judge: Claude Code, logged in to a Claude subscription. `gates.sh audit` and `vary.sh` also need Codex, logged
  in.
- To build a store with an LLM (every arm but dense, bm25, bilbo, mempalace and auto-memory): an OpenAI-compatible LLM
  endpoint with `GET /models` and JSON mode. The claude-mem arm runs Claude Code instead, and needs a Claude
  subscription token from `claude setup-token` or an Anthropic API key. The bilbo arm's notes store needs the token of
  `claude setup-token` (or a provider key, for a build by the API way) to write its notes, and none to replay kept
  answers.

## The shell

`flake.nix` and `flake.lock` pin every tool the scripts use but `claude` and `codex`, which come from your `PATH`.
Each script of `scripts/`, and `agent/run.sh`, enters the shell on its own; `arms/bilbo/binary.sh` needs only Docker.
To open it from the repository root:

    nix develop ./evals/retrieval

## The data

The corpus and the stores are archives in `dataset/`, which git ignores. They are published in the Hugging Face dataset
[deluccadev/bilbo-retrieval](https://huggingface.co/datasets/deluccadev/bilbo-retrieval), and `dataset.lock` pins
each one to its sha256 and the commit that published it. The scripts use an archive already in `dataset/`, else
download the pinned one and check its sha256, else build it.

## The corpus

`dataset/corpus-763988dcb3ab.tar.zst` holds 403 real coding sessions from twenty-two public projects, untouched: one
file per session, grouped by project. 401 are from Claude Code, 2 from Cursor.

The first five projects (iptvnator, kimi-cli, linear-cycle-drain, readaloud, port-cli; 145 sessions) were chosen by
their metadata. The other seventeen (safecast-map-MCP, bosarsalog, go-nuts, neuralips26, contoso, eldios-dotfiles,
content-factory, arosenfeld2003-cli, openclaw-skills, Cakebrew, entire-graph, superset-windows-arm64, wakil,
pablo-companion, hackerspub-android, MiscMetabar, cavecrew-mcp; 258 sessions) were added for `procedure` questions,
in four rounds. A no-LLM screen scored SWE-chat's Claude Code repositories for commands their sessions kept running
outside the repository: ssh, rsync, deploy and cloud CLIs, other machines' paths. Judges read the sessions and files
of the candidates, questions were mined from the ones they admitted, and a project joined the corpus when one of its
questions passed the audit. A project larger than the largest of the first five went in as the contiguous run of
its sessions with the highest screen score (neuralips26 is 22 of its 105 sessions).

This selection favours operations-heavy, thinly documented projects, so the added seventeen are not a sample of
SWE-chat. Not every licence is an open-source one: superset-windows-arm64 is under Elastic-2.0. The rounds, with
their judges, their counts and the licences of the projects of the last three, are in `questions/methodology.md`,
from "A third round: procedure from screened projects" to "A sixth round".

To get it:

    evals/retrieval/scripts/fetch-corpus.sh

The archive is checked against the sha256 pinned in the script, which also starts its file name. When it is neither
in `dataset/` nor in `dataset.lock`, the script rebuilds it from SWE-chat at a pinned revision, which needs `HF_TOKEN`.
It is packed the same way every time, so a rebuild gives the same bytes.

## The stores

A store is the memory one strategy builds from the corpus, `dataset/store-<arm>-<key>.tar.zst`, so searching a
published store needs no store-building LLM; judging retrieval still calls an LLM. The key hashes what shapes a
store: the corpus, the embedder, the LLM for an arm that uses one, a session limit, a seed, bilbo's scope, and the
files under `arms/<arm>/` but `check.py`, `search.py` and `compose.gpu.yaml`. Change any of them and the key
changes. `BILBO_EVAL_DERIVE` joins the key of any arm while it is set: give it on the command line of a bilbo
build or run, and never export it.

For this corpus, `dataset.lock` pins a store of every arm, and two of bilbo: without notes and with them. For an
earlier corpus, `corpus-1235aec0592a`, the first five projects, it pins a store of every arm but bm25 and bilbo. Two
of those, ai-memory's and hindsight's, are the seeds their current stores continue from.

| Arm | Strategy | LLM | Published store |
|---|---|---|---|
| [mem0](#mem0) | mem0, fed by its Claude Code plugin | yes | built with Claude Opus 5.5 |
| [dense](#dense) | the sessions in chunks, embedded | no | yes |
| [bm25](#bm25) | the same chunks, BM25 over each project's | no | yes |
| [bilbo](#bilbo) | the sessions as bilbo's `recall` ranks them, through the built bilbo | no, but the notes of the store with notes were written by Claude Sonnet 5.5 | yes, both, taken when your binary gives their key |
| [graphiti](#graphiti) | Graphiti's knowledge graph, fed one turn at a time | yes | built with Claude 5.5, then Gemini |
| [ai-memory](#ai-memory) | ai-memory, fed by its Claude Code hooks | yes | built with Claude Opus 5.5 |
| [hindsight](#hindsight) | Hindsight, fed by its Claude Code integration | yes | built with Claude Sonnet 5.5 |
| [claude-mem](#claude-mem) | claude-mem, fed by its Claude Code hooks | yes | built with Claude Haiku 5.5 |
| [mempalace](#mempalace) | MemPalace, fed by its Claude Code plugin hooks plus `mempalace sweep` | no | yes |
| [auto-memory](#auto-memory) | the memory files the developers' Claude Code wrote | no | yes |

To get a store:

    evals/retrieval/scripts/build-store.sh mem0

Without `BILBO_EVAL_LLM_MODEL`, the script takes the store in `dataset.lock` built from the current corpus, embedder
and arm files, and asks for `BILBO_EVAL_LLM_MODEL` (and `BILBO_EVAL_LLM_SMALL_MODEL`) when there are several. A store
already in `dataset/` is used as it is, with a warning when it is not the one in the lock, as after a local build. When
there is none, the script builds it, which needs the LLM for every arm but dense, bm25, bilbo, mempalace and auto-memory:

    BILBO_EVAL_LLM_URL=http://host.docker.internal:8080/v1 BILBO_EVAL_LLM_KEY=... BILBO_EVAL_LLM_MODEL=... \
      evals/retrieval/scripts/build-store.sh mem0

The script runs the arm's services with Docker Compose, feeds the sessions, packs the store and removes the
containers, even after a failure. Run it again after a stop and it resumes from the arm's last checkpoint (bilbo's
build starts again from empty stores and replays its kept answers). An LLM usage
limit only pauses it, for as long as the endpoint's `Retry-After` asks. An arm built in lanes (`x-lanes` in its
`compose.yaml`, claude-mem and mempalace) runs one build container per repository, all at once or as many at a time as
`BILBO_EVAL_LANES_AT_ONCE` allows, then merges their stores into one; a lane that fails leaves the others running, and a
rerun resumes each lane from its own checkpoint.

- `BILBO_EVAL_LLM_URL` is the URL the containers see. `host.docker.internal` reaches this machine, but on a Linux
  engine the server must listen on Docker's bridge (`172.17.0.1`) or on every interface, not on loopback alone.
- `BILBO_EVAL_LLM_HEADERS`, a JSON object, adds headers to every LLM call.
- `BILBO_EVAL_LLM_SMALL_MODEL`, optional, is the model for an arm's lighter calls; only Graphiti reads it. When it
  names a model other than `BILBO_EVAL_LLM_MODEL`, it joins that arm's key and the store's line in `dataset.lock`.
- The embedder uses an NVIDIA GPU when Docker reports one. `BILBO_EVAL_GPU=1` or `0` forces it.
- `BILBO_EVAL_EMBED_THREADS=N` caps an embedder on the CPU at N threads, so two CPU builds can share a host without
  thrashing. Like the device, it stays out of the key, and the manifest records it with the device.
- `BILBO_EVAL_LANES_AT_ONCE=N` runs at most N lanes at a time, each lane that ends freeing its place for the next, and
  `BILBO_EVAL_LANE_ORDER=a,b,...` starts the lanes it names first, in that order, and the others after them in the
  build's own order. Unset, every lane starts at once. A name that is not one of the build's lanes, or an N that is not
  a positive number, stops the build before any lane starts. Like the device, neither is part of the key.
- `BILBO_EVAL_PROJECT` names the Compose project (default `bilbo-retrieval-<arm>`), so a second build of an arm with
  another key, such as a trial, runs beside the first without touching its containers. One key has one work dir.
- `--rebuild` builds the store again. `--sessions N` builds from the first N sessions only: a trial, kept with the
  build's work files in `~/.cache/bilbo-evals` or `BILBO_EVALS_CACHE`, and never published. For an arm built in lanes,
  and for Hindsight, `--sessions repo:N,repo:N` takes the first N sessions of each repository named.
- `--check` then restores the store into fresh services and checks it with `arms/<arm>/check.py`, with no LLM. The
  build's work dir is removed only once the store passes. After a failed check it stays, so removing the archive and
  running again resumes from it (an arm built in lanes merges its lanes again without replaying them); only
  `--rebuild` starts from zero.
- `--key` prints the store's key for the current inputs and stops. `publish.sh` uses it to refuse a stale store.
- `--search <questions.jsonl> <out.jsonl>` restores the store into fresh services and runs `arms/<arm>/search.py` over
  the questions, appending its rows to the output. It never builds, and `search.py` is not part of the store's key.

Every arm but bm25, bilbo and auto-memory embeds with Qwen3-Embedding-0.6B on llama.cpp; bm25 and bilbo use only its
tokenizer.

### mem0

mem0 2.2.1, open source, fed by its own Claude Code plugin (0.3.3, same release). Each session is replayed through the
plugin hook by hook, as Claude Code would have called it, so the plugin decides what to keep and when to send it. All
sessions share one store and one timeline: sessions that overlapped interleave as they did. The build checkpoints
whenever no session is open.

What the replay changes:

- The plugin's call to mem0's hosted service becomes two open-source `add` calls, split the way the hosted service
  splits them: project memory under `agent_id` and personal memory under `user_id`, each with the plugin's
  instructions. The repository goes in metadata as `app_id`. The plugin's categories are dropped, since only the
  hosted service reads them.
- Memories and the extraction prompt carry the session's date, not today's.
- When a batch is longer than the embedder's context, mem0's lookup of the memories it already holds embeds only the
  batch's start and end. The LLM still reads all of it.
- The two Cursor transcripts are left out. The plugin never sees them.
- superset-windows-arm64's 14 sessions ran on Windows. The file paths the plugin reads from their tool calls are given
  at their POSIX form, `C:\Users\<name>\...` as `/Users/<name>/...`, as the MemPalace and auto-memory replays read them.

Search is mem0's full hybrid search: Qdrant, BM25 through `fastembed` and entity matching through spaCy. mem0 only
warns when BM25 or entity matching fails to load; the build stops instead. A store holds a Qdrant snapshot per
collection, mem0's SQLite file and a `manifest.json` with the versions, counts and LLM tokens.

`--check` restores the store into a fresh Qdrant twice. The counts must match the manifest, every memory in mem0's
history must be in Qdrant with the same text, both restores must give the same points, and four searches in each
project's memory and in the personal memory must find memories.

The published store was built from the 401 Claude Code sessions with Claude Opus 5.5, through a gateway that runs
`claude -p` for each call, and the embedder on an RTX 5070 Ti: 5,988 LLM calls, 111 million prompt tokens and 4.5
million completion tokens, in 14 h 5 min, with no usage-limit wait. It holds 12,182 memories.

### dense

The plain baseline: the sessions cut into chunks, each chunk embedded once, with no LLM. Searching it is exact nearest
neighbours over the vectors. The build checkpoints after every session.

A session's text is its main thread, from Claude Code or Cursor: user and assistant messages, tool calls with their
input, and tool results. Thinking and messages the harness injected are left out; compact summaries stay, labelled.
Consecutive messages pack into chunks of at most 512 tokens of the embedder's tokenizer, and a longer message becomes
windows of 512 tokens that overlap by 64.

A store holds `vectors.npy` (unit vectors as float16, row i for line i of `chunks.jsonl`), `chunks.jsonl` and a
`manifest.json`. llama.cpp reuses the start of the previous request, which would make a vector depend on the text
before it, so a one-token sentinel goes before every chunk, and a search must send it before every query. CPU and GPU
vectors differ only by floating-point noise, so the device is not in the key.

`--check` checks that the vectors, the chunks and the manifest agree and that every chunk lies within its session in
the corpus, then embeds five chunks again: each must point the way its stored vector does, at a cosine of at least
0.99.

The eval searches with `arms/dense/search.py`, the same way for both forms: dense has no tool of its own, so the
search is the plain one. The question's text is embedded by the build's embedder after the sentinel, in the query
format of Qwen3-Embedding's model card, `Instruct: {task}\nQuery:{text}`, with the task `Given a question about a
coding project, retrieve passages of past coding sessions that answer it`. Chunks were embedded with no instruction, as
the card says for documents. The vector is compared by cosine with every chunk of the question's project, exact and
best first; the 100 best are returned. Scope is the question's project, as a tool that runs in the repository would
see. A result reads as `Session started <time UTC>:`, then the chunk's text: its messages with their labels (`user:`,
`tool_use Edit:` and so on). The time is the session's first timestamp, read from the corpus at search time since a
chunk does not carry it, so a question about when something happened can be answered; Cursor's transcripts have none
and read `Session date unknown:`. Dense has no read step: a chunk is already whole.

The published store was built from the 403 sessions with the embedder on an RTX 5070 Ti, in 55 min: 114,516 chunks
from 156,115 messages, 46.7 million tokens.

### bm25

The keyword baseline: dense's chunks, scored with BM25, with no LLM and no embedder. It differs from dense only in how a
chunk is scored.

The build renders and packs the sessions with dense's own code and counts tokens with the same tokenizer, the
embedder's, through llama-server's `/tokenize`; nothing is embedded. The chunks come out byte for byte the ones in
the dense store. Each project's chunks then get a BM25 index of their own, so a term's weight comes from that project
alone: [bm25s](https://github.com/xhluca/bm25s) 0.3.11, Lucene's variant with k1 = 1.2 and b = 0.75, lowercased words of
two or more letters (`\b\w\w+\b`), bm25s's English stopwords and the Snowball English stemmer from PyStemmer. The
manifest records these settings, and search tokenizes with them. The build checkpoints after every session.

A store holds `chunks.jsonl` (dense's rows), `index/<project>/` (one saved bm25s index per project, document i the
project's i-th chunk in `chunks.jsonl`) and a `manifest.json`.

Search scores the question's project only, in both forms, and returns the 50 best chunks with a score above zero,
best first, each as its text after its session's start time, as for dense. A query with no word in the project's
vocabulary returns nothing.

`--check` checks that the chunks and the manifest agree, that every chunk lies within its session in the corpus and
that five chunks have the token counts the tokenizer gives them now, then builds each project's index again from the
chunks: it must hold as many documents and terms and rank three queries the same, scores included.

The store was built from the 403 sessions on a laptop CPU in 18 min: the 114,516 chunks of the dense store, 302,519
terms over the twenty-two indexes.

### bilbo

The sessions as bilbo's own keyword search ranks them, through the bilbo built from the checkout under test. No
embedder, and no LLM but to write the notes of the store with notes ([bilbo's rows](#bilbos-rows)). Both stores of
the judged rows are published, and each is taken only when the binary built on your machine gives its key.

**The binary.** `arms/bilbo/binary.sh` builds the Linux binary in Docker (`rust:1.99.1-trixie` pinned by digest, the
repository mounted read-only, cargo's folders in the eval cache) into `arms/bilbo/bin/bilbo`, which git ignores. The
store's key hashes that file, so another binary is another store, and the binary is per machine architecture, so the
key is too: run `binary.sh` before `build-store.sh bilbo`, with or without `--key`.

**The build** starts from empty stores. For each repository in name order it runs `bilbo remember /corpus/<repo>
--kind session`; with `--sessions N`, the first N sessions in the order of bm25's build are copied to a folder of
their own and that folder is remembered. Each run must exit 0 with `refused 0` and one `new` a file. `bilbo read
<session id>` then gives each session's entry id, written to `entries.jsonl` (store, entry id, repo, session file).
With `BILBO_EVAL_DERIVE` set, `bilbo derive` writes the notes next ([bilbo's derive
step](arms/README.md#bilbos-derive-step)). One `bilbo reindex` a store follows, which must count the sessions and the
note entries with `unread 0` and `failed 0`, then one `bilbo recall --budget 4000 -- user assistant`, whose `searched
N entries` is kept as the store's `indexed`, the entries recall searches: a session with no chunk is not one. With M
the note entries that hold a note, the build stops unless N is above M and at most M plus the sessions. The query log
that recall wrote is removed, so the archive holds no `queries.log`.

**The scope** is `BILBO_EVAL_SCOPE`, part of the key. `all`, the default, puts the 22 repositories in one store:
every judged row is of that scope. `repo` makes one store a repository, as bm25's indexes are. No run of that scope
was judged.

**A store** is a folder of `/work/store/stores/<name>/` holding `root`, `state`, `cache`, `home` and `config.toml`
(`follow = []`, and in a store with notes the `llm.*` and `derive.*` settings). Every `bilbo` run sets `HOME`,
`BILBO_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` and `BILBO_CONFIG` to them, at the same paths in the build, the
check and the search, since the catalog and the state folder record them; a search that sets `question_words` reads
a config file of its own. The archive holds every store's folder whole, with `entries.jsonl`, `manifest.json` and,
for a store with notes, the kept answers.
The manifest has the key and its inputs, the scope, `remembered` (the folder the sessions were remembered from:
`/corpus`, or `/tmp/staged` for a limited build), bilbo's version and the binary's sha256, and each store's
repositories, entries, note entries, indexed, chunks and index bytes.

**The search** runs `bilbo recall --budget 8000 -- <text>` once for each form, over the one store (scope `all`) or
the store of the question's repository (scope `repo`), and returns the hits as recall prints them: the chunks as the
row's `results`, the notes as its `notes`. The budget is 8,000 so that `pack.py` always has enough to fill its
context: recall's own packing spends tokens on headers and on text that `pack.py` counts again, so a budget of the
pack's size can end the answer before `pack.py` has its tokens.

`search.py` and `check.py` parse what recall prints and stop on a line they do not know:

- **A hit's header** is `=== <ref>\t<n> line(s)`, then a Markdown hit's capture label (`\tfile:<path>`, `\turl:<url>`
  or `\tdoc:<name>`) or a kind word such as `\tnote`, `\tpart k/m` and `\tcut` when they apply. `<ref>` is
  `<id>#r<a>[-<b>]`, where `<id>` is the entry's short id (10 characters) or, when two entries of a store end alike,
  its whole id (26 characters).
- **A hit's entry** is the row of `entries.jsonl` with that whole id, or the one row of the store whose id ends with
  the short one. A short ref that two rows of one store end with stops the search, since bilbo must have printed
  the whole id. A note's entry is the parent its first line names.
- **Standard error** holds `bilbo: searched N entries`, `bilbo: passed over: ...` (copies, further parts of a
  record, hits over the entry cap) and `bilbo: typos: <term> as <near>[, <near>]...[; ...]` (terms of `a` to `z`).
- **Standard output** can end, after the last hit's lines, with one line `more: …`, the command for the answer's
  next page. It is accepted only when it equals the command the script expects for its own arguments, and it gives
  no hit. A run that says `nothing matched` prints no byte there.

`search.py` reads no setting from the environment. Its `run(settings, store=, questions=, out=, binary=)` takes
`budget`, `notes_budget`, `question_words`, `candidates`, `typo_terms`, `pair_weight` and `in`, and stops on any
other key; run as a script it uses `DEFAULTS`, a budget of 8,000 and `None` for the rest, which leaves each key at
bilbo's default. The four paths default to the container's, so a run on the host is the same code with other paths.
`search.py lines` and `search.py loop` check the parsers and the question loop with no store and no binary.

A result holds `text`, `ref` (as printed), `entry` (the 26 characters), `repo`, `session`, `lines`, `part`, `rank`
and `cut`, so a comparison finds the eval chunk it is. A row of a search holds `id`, `form`, `seconds`, `results`,
`notes`, `passed` (`copies`, `parts`, `capped`: the counts of the `passed over` line, 0 when absent), `typos`
(`[[term, [near, ...]], ...]`, empty when absent) and `run` (`store`: the manifest's key; `driver`: the first 12 hex
of the sha256 of the `drive.py` that ran, null with none; `settings`: every setting in force).

**A scoped search** (`in` set to `repo`) passes `--in <remembered>/<the question's repo>`. Its stderr line
`bilbo: --in kept N entries` is then required, and N must be that repository's rows of `entries.jsonl` and its note
entries. Every result must be of the question's repository. The line's own `and left out M of the best K` part is
accepted; the stale-hit warning (`left out N hits the store no longer gives as indexed`) and
`--in ... names no entry` never are, and with no `in` the `--in kept` line is not accepted. A scoped row also holds
`in` (the value passed) and `kept` (the count printed).

**A variant** is a driver: a folder of `scripts/variants/` whose `drive.py` calls `run` with its own settings.
`evals/retrieval/scripts/eval.sh bilbo --driver evals/retrieval/scripts/variants/<name>` keeps the run in a folder
of its own (`<arm>-<store>-<search>-driver-<first 12 hex of the sha256 of drive.py>`), seeds its judge cache from
the run without a driver and writes `"driver"` into `score.json`.
`evals/retrieval/scripts/build-store.sh bilbo --search <questions> <out> --driver <the same folder>` searches
alone. The rows use `in-repo` alone.

| Variant | Settings |
|---|---|
| `wide-no-words` | budget 1,000,000, question words none |
| `wide` | budget 1,000,000, the default question words |
| `budget-4600` | budget 4,600, notes budget 0 |
| `budget-4000` | budget 4,000, notes budget 0, for the hits a 4,000-token answer holds |
| `candidates-1000` | budget 1,000,000, question words none, 1,000 candidates |
| `in-repo` | `in` = repo |
| `in-repo-wide` | `in` = repo, budget 16,000, 1,000 candidates: the same scoped search with twice `--budget` and the longest candidate list |
| `in-repo-capped` | `in` = repo, 3 candidates: a search cut short on purpose, for `--exhausted` to refuse |
| `pair-weight` | `pair_weight` set to its default, 0.25: the same ranking as a run with no driver, with the weight in each row's `run.settings` |
| `pair-weight-off` | `pair_weight` = 0: the bonus for two query words in a row off, the other side of every comparison of it |

`scripts/variants/notes/` holds the notes store's setting, `derive.json`, and is no driver: `--driver` refuses it.

**Without a judge**, `scripts/reference.py` and `scripts/compare.py` set a run beside the bm25 arm's:

- `compare.py --proxy <contexts-4000.jsonl> <questions.jsonl> <classes.json>` prints the share of a question's
  facts whose evidence quote is whole in the packed context (plain, and weighted by class) and how many contexts
  `pack.py` cut.
- `compare.py --hits <search.jsonl>` prints the mean number of results a search.
- `compare.py --exhausted <contexts-4000.jsonl> <search.jsonl> <wide search.jsonl>` gives each context `pack.py`
  did not cut a verdict, from the scoped row and the wide one (`in-repo-wide`): `not exhausted` (the scoped last
  result is cut, or the wide list opens with all of the scoped one and holds more), `exhausted` (the same results,
  none cut, and the wide search's results plus its `passed` counts fewer than its candidate limit), `cannot tell`
  (anything else). It exits 0 only when every verdict is `exhausted`.

**`--check`** checks that the manifest's sessions and the entry rows are the corpus's (as many as the limit says) and
that every store answers `bilbo recall --budget 4000 -- user assistant` with exit 0, as many searched entries as the
manifest's `indexed` and well-formed headers. Every ref of that probe must be a short one unless another entry of the
store ends alike, and `bilbo read` must take the first. `recall --in <remembered>/<repo>` for the first repository
must exit 0 with `bilbo: --in kept N entries`, N the repository's entries with its note entries, and a query of
stopwords only must exit 1 with `bilbo: nothing matched`. A store with notes must also answer `recall --kind note`
with notes alone, and print no note with `BILBO_RECALL_NOTES_BUDGET=0`.

#### bilbo's rows

The arm's eight rows are the rungs of one ladder, each with its own label and results file. A row is three
choices: the store (without notes, or with the notes `derive` writes), the search (no driver, or the `in-repo`
driver) and the pack (`BILBO_EVAL_ROWS`: the chunks' tokens and, after a dash, the notes').

Get the stores first, since `eval.sh` builds none. The store without notes serves the rows with no notes:

    evals/retrieval/arms/bilbo/binary.sh
    evals/retrieval/scripts/build-store.sh bilbo --check

The store with notes serves the others:

    BILBO_EVAL_DERIVE="$(cat evals/retrieval/scripts/variants/notes/derive.json)" \
      evals/retrieval/scripts/build-store.sh bilbo --check

`BILBO_EVAL_DERIVE` is part of the store's key, so the two stores sit side by side. The key also hashes the binary.
The published stores, `ebaf760d4d5b` and `42317474d84a`, are of the binary built at `2f1ce86` for Linux on
`aarch64`: `build-store.sh` downloads them when your checkout and binary give those keys, and builds its own stores,
under other keys, when the binary differs by a byte.

`derive.json` names Claude Sonnet 5.5 through the `claude` tool with `"write": false`: the build replays the answers
kept in `<cache>/answers/bilbo` and asks the provider nothing, and it stops at the first request with no kept
answer. The published archive of the store with notes holds those answers: copy its `store/answers/anthropic-tool/`
to `<cache>/answers/bilbo/anthropic-tool/` and a build at `2f1ce86` replays them on any machine
([bilbo's derive step](arms/README.md#bilbos-derive-step)). They match while bilbo sends the same requests; after a
change of an instruction, the notes are written again by a paid build, with `"write": true` and a token.

Run every command from the repository root with each path written in full. A path relative to `evals/retrieval`
fails there, and a `cat` of `derive.json` that fails leaves `BILBO_EVAL_DERIVE` empty, so the notes rows would be
judged on the store with no notes. In the table, `<derive.json>` stands for
`"$(cat evals/retrieval/scripts/variants/notes/derive.json)"` and `<in-repo>` for
`evals/retrieval/scripts/variants/in-repo`. Each results file is a copy of the score file its command writes in the
run folder.

| Row | Label | Store | Search | Pack | Command | Copied from |
|---|---|---|---|---|---|---|
| `bilbo` | bilbo 1.0.0 | no notes | no scope | `4000` | `evals/retrieval/scripts/eval.sh bilbo` | `score.json` |
| `bilbo-in` | bilbo 1.0.0, `--in` | no notes | `in-repo` | `4000` | `evals/retrieval/scripts/eval.sh bilbo --driver <in-repo>` | `score.json` |
| `bilbo-notes-4000` | bilbo 1.0.0 with AI notes | notes | no scope | `2500-1500` | `BILBO_EVAL_DERIVE=<derive.json> BILBO_EVAL_ROWS=2500-1500 evals/retrieval/scripts/eval.sh bilbo` | `score-2500-1500.json` |
| `bilbo-notes-in-4000` | bilbo 1.0.0 with AI notes, `--in` | notes | `in-repo` | `2500-1500` | `BILBO_EVAL_DERIVE=<derive.json> BILBO_EVAL_ROWS=2500-1500 evals/retrieval/scripts/eval.sh bilbo --driver <in-repo>` | `score-2500-1500.json` |
| `bilbo-room` | bilbo 1.0.0, its own answer size | no notes | no scope | `6500` | `BILBO_EVAL_ROWS=6500 evals/retrieval/scripts/eval.sh bilbo` | `score-6500.json` |
| `bilbo-in-room` | bilbo 1.0.0, `--in`, its own answer size | no notes | `in-repo` | `6500` | `BILBO_EVAL_ROWS=6500 evals/retrieval/scripts/eval.sh bilbo --driver <in-repo>` | `score-6500.json` |
| `bilbo-notes` | bilbo 1.0.0 with AI notes, its own answer size | notes | no scope | `4000-2500` | `BILBO_EVAL_DERIVE=<derive.json> BILBO_EVAL_ROWS=4000-2500 evals/retrieval/scripts/eval.sh bilbo` | `score-4000-2500.json` |
| `bilbo-notes-in` | bilbo 1.0.0 with AI notes, `--in`, its own answer size | notes | `in-repo` | `4000-2500` | `BILBO_EVAL_DERIVE=<derive.json> BILBO_EVAL_ROWS=4000-2500 evals/retrieval/scripts/eval.sh bilbo --driver <in-repo>` | `score-4000-2500.json` |

The first four rows are at the 4,000 tokens of every other arm and stand on the [scoreboard](#scoreboard). The pack
`2500-1500` splits those 4,000 between chunks and notes in about the proportion of recall's two defaults, 4,000 and
2,500; it was fixed before the rows were judged ([Scoreboard](#scoreboard) says what had been counted before). The
other four rows are at
[bilbo's own answer size](#bilbo-at-its-own-answer-size).

### graphiti

graphiti-core 0.30.2 on Neo4j 5.26, fed the way Graphiti's authors feed a conversation: each turn of a session is one
`message` episode, `Developer (user): ...` then `Claude Code (assistant): ...` with everything Claude Code said in
answer, at the turn's real time. Episodes are added one after another in the order they happened, across all twenty-two
projects, in the one group the Graphiti MCP server calls `main`; each session is one saga. Entity types are the ten
the MCP server ships, and everything else stays at Graphiti's defaults. The graph is the checkpoint: each episode is
written in one transaction, so a rerun skips those already there.

What the replay leaves out: tool calls and their results, subagents, compaction summaries, notices and the two Cursor
transcripts. A turn the user interrupted keeps the reply they saw.

A session continued from another machine (`claude --teleport`) starts at its own first record, under its own id: the
history it brought ran on the other machine and becomes no episode.

Graphiti's generic OpenAI client is subclassed to send its lighter calls to `BILBO_EVAL_LLM_SMALL_MODEL` when set,
count tokens and wait out a 429. A call the model's safeguards refuse, or one an Antigravity (`agy/`) model fails, goes
to `gpt-6.1-sol` at once instead of being retried, since every retry is one more flag on the account. kimi-cli's,
hackerspub-android's and readaloud's text drew repeated refusals, and Graphiti puts the group's last 10 episodes in its
prompts, so the main-model calls of an episode whose window holds one of those repositories go to `gpt-6.1-sol` too;
its small calls stay. The manifest counts both (`llm.fallback`, `llm.routed`). A store holds a `neo4j-admin` dump of
the database and a `manifest.json` with the versions, counts and LLM tokens by model and prompt.

`--check` loads the dump into a fresh Neo4j. The search indexes must come online, the counts must match the manifest,
every saga must start and end with its earliest and latest episode, the stored vectors of 20 entities and 20 facts
must match the embedder's, and four searches with no LLM must find facts and entities.

The eval searches the way the Graphiti MCP server's two search tools do, with the embedder and no LLM, for both forms:
`search_memory_facts` (`Graphiti.search`, BM25 and cosine over facts fused by RRF) and `search_nodes`
(`NODE_HYBRID_SEARCH_RRF` over entities). The server's instructions name both as core tools and prefer neither, so the
results alternate by rank: fact 1, entity 1, fact 2, and so on. Each tool returns 100 results instead of its default
10, so the budget fills. Scope is the question's project: the search first splits the loaded copy of the dump into one
group per repository (`owner__name`), and searches `group_ids=[repo]`, as a developer would with one group per
project. An episode goes to its session's repository. An entity goes to every repository whose episodes mention it
or whose facts touch it, one copy each; a fact goes to the repositories of the episodes it cites, between that
repository's copies of its entities, citing only its episodes. The build merged 455 of 14,214 entities (3.2%) across
repositories, since all shared one group; their copies keep the one summary, which can mix repositories, and that
residue stays. 42 facts cite episodes of several repositories. After the split no item is left in `main` and no
relationship joins two groups, or the search stops. A fact reads as its text with the `valid_at` and
`invalid_at` dates the tools return beside it, so a superseded fact is marked; an entity reads as its name, its type
when it has one beyond `Entity`, and its summary.

The store of the first five projects, `store-graphiti-3c33dd5aff9e`, splits the models as Graphiti's library does:
Claude Opus 5.5 extracts entities and facts and merges duplicate entities, and `gpt-6-luna` makes the small calls (fact
deduplication and contradiction, dates, entity attributes and summaries). It was built through a gateway that runs
`claude -p` or `codex exec` for each call, with the embedder on an RTX 5070 Ti: 18,797 LLM calls (2,437 Opus, 16,360
luna), 139 million prompt tokens and 3.0 million completion tokens, in 11 h 2 min, 1 h 27 min of it waiting out the
account's usage limit. It holds 828 episodes, 4,564 nodes and 8,705 facts, 2,069 of them invalidated by later ones.

The published store of this corpus, `store-graphiti-eac10edab868`, was built through the same kind of gateway (`claude
-p`, `codex exec` or `agy`) with the embedder on the CPU (6 threads). Its models changed as the subscriptions' weekly
limits ran out, each time carrying the graph built so far over to the new key; the manifest's `carried_over` lists every
hop with its episodes, key and models:

- episodes 1-553: Claude Opus 5.5, with `gpt-6-luna` on the small calls;
- 554-3,380: Claude Opus 5.5, with Claude Sonnet 5.5 on the small calls;
- 3,381-3,412: the same two through Antigravity (`agy/claude-opus-5-5-medium`, `agy/claude-sonnet-5-5-medium`);
- 3,413-4,547: Gemini 4 Argon, with Gemini 3.8 Flash on the small calls, through Antigravity
  (`agy/gemini-4-argon-medium`, `agy/gemini-3.8-flash-medium`). These name the store's key and its line in
  `dataset.lock`.

Before the last switch, Argon with Flash and `gpt-6.1-sol` on both were each run on 30 episodes (3,338-3,367) from the
same graph and compared with what Claude had built from them. Argon with Flash came closer on entities (F1 70% against
67%) and on facts (54% against 47% at a 0.85 semantic match), with a shuffled control at 4% or less. Gemini left 24
graphiti-core warnings the earlier episodes did not (a duplicate resolution or a fact's endpoint missing, a summary for
an unknown entity), most of them on superset-windows-arm64.

The build made 102,447 LLM calls: 60,491 on Claude subscription logins (8,277 Opus, 52,214 Sonnet), 697 on Claude
through Antigravity, 29,468 on Gemini (3,094 Argon, 26,374 Flash), 10,044 on luna and 1,747 on `gpt-6.1-sol` (1,707
routed, 40 refused or failed elsewhere). They took 989.1 million prompt tokens and 90.3 million completion tokens, in
123 h 32 min of ingest between 2026-10-20 and 2026-10-27 14:43 UTC; the rest of that time went to waiting out usage
limits. It holds 4,547 episodes in 401 sagas, 14,214 entities and 43,677 facts, 7,167 of them invalidated by later
ones. On the store of the first five projects, CPU vectors matched the GPU's to a cosine of 0.9956 at worst, yet
changed 6.2% of Graphiti's duplicate-entity candidates, so a GPU build would not give this graph even with the same
models.

### ai-memory

[ai-memory](https://github.com/akitaonrails/ai-memory) 2.6.3, fed by its own Claude Code hooks. Each session is
replayed hook by hook into `ai-memory hook`, which spools each event into one `ai-memory serve` in the same container,
as on a developer's machine. All sessions share one store and one timeline, and the build checkpoints whenever no
session is open.

It is set up the way its docs tell a Claude Code user to get the best recall: assistant capture, LLM consolidation at
SessionEnd and at each compaction, and Qwen3's query instruction. Its scheduler reviews one finished session per
project an hour, too slow for a replay, so the build runs `ai-memory auto-improve` once per session itself. Its review
also reads the `decisions/` and `gotchas/` pages it writes, as the docs advise, so it patches a lesson instead of
proposing it again. The forget sweep is off, so no session page ages out. The manifest lists every setting that differs
from a fresh install, with the doc or source line that asks for it.

What the replay changes:

- Each event carries the time it happened, which ai-memory keeps for sessions and observations. Pages get the time of
  the build.
- Each project is a minimal git checkout with its GitHub remote, which is all the hook reads to name a project.
- The LLM sits behind a small gateway in the build that waits out a 429 and retries a 5xx. On its own, ai-memory gives
  up after three tries and keeps a rule-based page.
- The two Cursor transcripts are left out. The hooks never see them.
- superset-windows-arm64's 14 sessions ran on Windows. They are replayed at the POSIX form of their paths,
  `C:\Users\<name>\...` as `/Users/<name>/...`, for the directory a session runs in and for the `file_path`,
  `notebook_path` and `path` of its tool calls, in the project folder Claude Code named after the Windows path. Prompts,
  commands and tool results stay as recorded.
- 47 of the 401 sessions started in a directory outside their repository's main checkout. The hook finds no git
  remote there and names the project after the folder. ai-memory later renamed two such projects, MiscMetabar's and
  go-nuts' first, to their repository's name once a session ran in the main checkout, so 11 of these sessions
  (MiscMetabar's 8 and 3 of go-nuts') are filed with their repository. The other 36, mostly hackerspub's worktrees,
  keep a project named after their folder. Nothing was changed for them.
- One pablo-companion transcript, `2026-03-03T155149Z--e4c6252f-...jsonl`, is a session continued from another
  machine: lines 2-124 are the history of session `3bd82088` there, in `/home/user/pablo-companion`, and the rest is
  `e4c6252f` on the developer's Mac, in `/Users/kurtn/Developer/pablo-companion`. The replay takes a session's id and
  directory from its first record, as the other replay arms do (mem0's published store among them), so it sends the
  whole file as `3bd82088` from `/home/user/pablo-companion`. ai-memory files that session in a project named after the
  folder, its last events land in `pablo-health-pablo-companion`, and the server ignores its SessionEnd, so it is never
  consolidated or reviewed. On the Mac, ai-memory would have seen only `e4c6252f`, in `pablo-health-pablo-companion`,
  with its own SessionEnd.

The store starts from the published store of the first five projects, `store-ai-memory-340652c60c1e` (sha256
`38e4057f4d4d2096c61e2e53d099eccf1ffb78ebb72162babd16acbde00570ad`): its 143 sessions are byte-identical here, and
the build restores it as its first checkpoint, then replays only the other 258 sessions. The seed is in the store's
key, and the manifest's `seed` block holds its own numbers, while every other count covers both runs. ai-memory's jobs
read only their own session and project, so each new project gets what a full replay would give it. Three things
differ from one: the cross-project profile words a topic shared by a new project and one of the first five from the
new project's page, the first five projects' pages carry the date of the first build and the others the date of this
one, and the first five projects are kept as published instead of replayed again.

The daemon's wiki lint is switched off: it runs a minute after the first start and then daily by the wall clock, so a
store restored from a checkpoint more than a day old would write a lint page into every old project at its first
start, where a fresh build finds nothing to lint. A page an approved proposal writes has no vector until the daemon's
own backfill embeds it, which runs every 5 seconds here instead of every hour. `ai-memory auto-improve --project` takes
a project name, and the server refuses a name that is also another project's key (go-nuts, also the legacy key of
`entireio-go-nuts`): a real user's command would fail the same way, while the daemon's scheduler, off in this build,
addresses projects by id. A session of such a project that was not reviewed before its name became ambiguous is not
reviewed; the manifest lists these under `auto_improve.unaddressable`, and `--check` leaves those projects out of its
searches and lists them.

Search is ai-memory's own: SQLite full text, entities and links, plus vectors. A store holds the extracted
`ai-memory backup` (the wiki, `db/memory.sqlite` and `config.toml`) and a `manifest.json`. `ai-memory serve` starts on
a store only with `AI_MEMORY_EMBEDDING_BASE_URL` set.

`--check` reads the store as packed: SQLite's integrity, the counts against the manifest, the wiki file and vector of
every latest page, and up to five pages embedded again. It then serves a copy with no LLM and maintenance off, and
four searches in each project must find pages through the vectors.

The eval searches the way an agent recalls: the MCP tool `memory_query`, on a served copy with the embedder, no LLM and
maintenance off, as for `--check`. Scope is every ai-memory project in the workspace `default` that holds a session of
the question's repository, passed as `scopes`: the one named after its GitHub remote (`4gray-iptvnator` for
`4gray__iptvnator`) and the ones named after a worktree's or another folder, as the manifest's `projects` lists them.
No project holds sessions of two repositories. A query with `scopes` leaves out the `_global` scope, whose profile
pages were harvested from every developer. The 15 projects that hold only observations of a session, filed under a
folder its commands ran in, hold no session and are not searched. hackerspub-android's 26 projects pass the server's
cap of 25 scopes, so its query runs once per 25 and the hits merge as the server merges its scopes, by rank, then
path. `go-nuts`, a folder project of go-nuts' 2 sessions, is also `entireio-go-nuts`'s legacy key, which the server
refuses as ambiguous: it is left out, as a real user could not name it either. With Claude Code, no ai-memory
hook searches with the prompt: `UserPromptSubmit` prints `{}`, and `SessionStart` injects only an open handoff, which
the prompt does not shape. So the `prompt` form, like the `query` form, sends its text to `memory_query`. The tool
returns 100 results instead of its default 10, so the budget fills, in the response's order: the projects' pages, or
the raw observations it falls back to when no page matches.

`memory_query` returns snippets, not pages, and its MCP instructions tell an agent to read a page past its snippet with
`memory_read_page`, and always for a `_rules/`, `gotchas/`, `procedures/` or `decisions/` page. The eval's rule, the
same k as claude-mem's: the top 3 pages by `memory_query`'s rank, whatever their namespace, are read with
`memory_read_page` (by path, in the project that holds the page, since a scoped hit does not name it; the store's page
id says which) and read as their path, their title and their whole body, frontmatter left out. The rest read as their
path, their title and the snippet `memory_query` returns, an FTS5 excerpt of about 24 tokens around the matched terms,
or up to 240 characters of the page's own text for a page found by another stream, with the `<mark>` tags removed. Raw
observations are not pages and have nothing to read. Both forms follow the rule, since both are an agent's
`memory_query`.

The published store was built in two runs with Claude Opus 5.5, through a gateway that runs `claude -p` for each call,
and the embedder on an RTX 5070 Ti. The first run built the first five projects: 358 LLM calls, 22.8 million prompt
tokens and 1.2 million completion tokens, in 4 h 38 min, 1 h 27 min of it waiting out the account's usage limit. The
second run restored that store and replayed the other 258 sessions: 680 calls, 42.4 million prompt tokens and 2.5
million completion tokens, in 5 h 53 min, with no usage-limit or brake pause. A memory guard on the shared machine
stopped it once, about 8 minutes after its checkpoint at 246 sessions; it resumed from that checkpoint, and the calls
it threw away (16 consolidations and 4 profile calls, 1.4 million prompt tokens) are not counted. Together: 1,038
calls, 65.2 million prompt tokens and 3.7 million completion tokens, in 10 h 31 min. The store holds 135,521
observations and 1,242 pages: 396 session pages, all consolidated by the LLM, and 846 more from 885 approved
auto-improve proposals and the profile passes (two profile pages and three `_slots` pages among them). Two sessions of
go-nuts were not reviewed (see above). kimi-cli's pages are mostly in Chinese, the language its developer wrote in,
since no `_prompts/consolidation.md` pins one; for the same reason a few of bosarsalog's and cavecrew-mcp's pages are
in German.

### hindsight

[Hindsight](https://github.com/vectorize-io/hindsight) 0.10.3 on Postgres with pgvector, fed by its own Claude Code
integration (`hindsight-coding-agents` 0.8.0, run against a self-hosted server rather than the Cloud it defaults to).
Each session is replayed through the integration's Stop hook, which reads the transcript when a turn ends and sends what
is new; the integration's setup engine configures each repository's bank first. Each repository has its own bank, and
its sessions are replayed in their own timeline, all repositories at once against the one server: banks share nothing.
Every hour the build checkpoints: each repository's lane stops at its next Stop, and when all have, it saves the
backup, the open sessions' replay state and the integration's files, so a rerun resumes in the middle of a session.

It is set up the way the integration sets up a Claude Code user: its coding missions, a conversation strategy with
12,000-character chunks, knowledge labels, observations in one shared scope and five knowledge pages. Extraction is
concise, the integration's default. The five similarity thresholds Hindsight calibrated for its own embedder are matched
to Qwen3's, as its docs ask when the model changes, and Qwen3's query instruction is on, which also acts at build time
when consolidation recalls. Hindsight cuts every text it embeds at a cap counted in its own o200k tokens, and Qwen3
counts 1.005 to 1.052 times as many on the first five repositories' pages, so the cap is 7,424, which kept a whole
knowledge page inside an 8,192-token context; it counts up to 1.12 times as many on the other 17 repositories' pages, so
the embedder runs at a context, batch and ubatch of 16,384 and the cap stays the first five repositories' (a longer page
is embedded from its start). Texts under 8,192 tokens embed to the same vectors at either context. Pages refresh hourly
when stale; the build runs that schedule on the sessions' own clock. A refresh is stamped at its due time plus how long
it took, which with the repositories replayed at once includes waiting on the others, so refresh times and counts can
differ from a build that replays them one at a time. The manifest lists every setting that differs from a fresh install,
with the doc or source line that asks for it.

What the replay changes:

- Git history, the codebase survey and imports of past sessions are off: they read things outside the corpus. Every
  retain carries the session's time, which the hook takes from the transcript.
- The session-start and prompt hooks are not run: they write no memory. The setup engine runs once per bank.
- A Stop fires where Claude Code's own record of it sits in the transcript, and otherwise where a reply ends. A resumed
  session's copied history is written to the transcript but fires nothing.
- A session continued from another machine (`claude --teleport`, pablo-companion's `e4c6252f`) holds the earlier
  session's records at the start of its transcript. They are written to the transcript and fire no Stop, the session
  starts at its own first record under its own id (the file's), and its working directory is that of its own first
  record.
- superset-windows-arm64's 14 sessions ran on Windows. They are replayed at the POSIX form of their paths,
  `C:\Users\<name>\...` as `/Users/<name>/...`, as the other arms read them: the repository's checkout, and so its bank
  and its pages' scope, are named `fork-superset-windows-arm64`, and the Stop's `cwd` has the same form. The transcript
  lines stay as recorded.
- Transcripts are split on `\n` only, as Claude Code writes them: bosarsalog's `fea1333a` has U+0085 and Cakebrew's
  `c5508f23` U+2028 inside a line, and the integration's own reader keeps both whole.
- Every session of a repository goes to that repository's bank. Two readaloud sessions start in `/home/noah/projects`
  and `/home/noah`; live, the integration would name banks after those directories.
- After each Stop the build waits until the bank has finished the retain, its consolidation and any page refresh, as the
  minutes before the next prompt allow live.
- The LLM sits behind a small gateway in the build that waits out a 429 and retries a 5xx. On its own, Hindsight retries
  three times with short backoffs, or parks the whole retain and extracts it again later. The gateway waits out the
  proxy's 429 for as long as its Retry-After says, and Hindsight's LLM and refresh timeouts let a call wait up to 7
  days, a weekly usage reset.
- Every call is `claude -p` behind the L3 proxy, on the API keys of Console orgs linked to Max plans (their monthly
  credit) and then Max subscription logins. The requests have the same model, flags, system prompt, tools and
  anthropic-version on every route, but are not byte-identical: a subscription login marks the system blocks for a 1 h
  cache and an API key for a 5-minute one. The seed's subscription calls ran on a logged-in config dir, where Claude
  Code also adds a system-reminder with the account's email (about 160 tokens) to the first user message; this build's
  run on a setup-token, which adds none, as an API key adds none. The seed's calls ran through the proxy on a macOS
  host and this build's on a Linux host, so the environment block of the first user message names another platform
  and shell (about 30 tokens). The store holds no trace of the reminders or the block. The manifest counts the calls by
  route (`llm.calls_api_key`, `llm.calls_subscription`); the seed's calls, all by subscription, are in `seed.llm`.
- The two Cursor transcripts are left out. The hook never sees them.

Search is Hindsight's recall: semantic, keyword, graph and temporal retrieval fused and reranked by a local
cross-encoder, with no LLM. It is not what the integration gives an agent per prompt, which is an LLM reflect with page
and observation fallbacks; the manifest's `recall.prompt_time` lists that path. Nor is it one of the integration's
tools: the agent gets a search over the bank's five knowledge pages and an LLM reflect.

The eval runs recall for both forms, as Hindsight's own MCP server's `recall` tool calls it: every fact type (world,
experience, observation) and budget `high`, its defaults, in the bank of the question's repository, with
`query_timestamp` at the corpus's last session (`recall.last_session_time`) so recency is measured from the corpus and
not the wall clock. `max_tokens` is 8,192 instead of the tool's 4,096, so the budget fills. A result reads as its text
with the date recall returns beside it: when it happened, else when it was mentioned. The search is slow on a CPU:
the cross-encoder scores up to 300 candidates per recall (`RERANKER_MAX_CANDIDATES`, at every budget), about 25 s each
on a laptop's Docker, so all 143 questions took 70 minutes. A store holds a `hindsight-admin backup`
of the database (facts, observations, entities, links, pages, operations and LLM traces, each with a 100-character
preview of its prompt and answer) and a `manifest.json`.

`--check` restores the backup into a fresh database, rebuilds the per-bank vector indexes and starts the server with no
LLM. The counts, documents, pages and schema version must match the manifest, and three facts per bank must come back
when searched by their own text. Up to 20 memories per bank are embedded again as Hindsight embedded them: observations
and facts whose entity names can be rebuilt exactly must match their stored vectors to a cosine of 0.99, while a fact
whose stored entity names differ from the extracted ones is rebuilt approximately, must reach 0.97 and must still be its
own nearest stored vector.

The store starts from the published store of the first five repositories, `store-hindsight-9b271a98abd1` (sha256
`679be3896b0b16bcad33216dc5a94568f79f29ad5fd1dc214b1217e7aab5aea6`): its 143 sessions in five banks are replayed again
nowhere, since their files are byte-identical here. The build restores it as its first checkpoint, after guards on its
key, model, settings, pins, embedder, losses and sessions, and replays only the 17 new repositories. The seed is in the
store's key and the manifest's `seed` block holds its own numbers, while every other count covers both runs. A bank
shares nothing with another, so each new bank gets what a full replay would give it; the five seeded banks are kept as
published, their created, updated, operation and trace times those of the first build. The seed ran with Hindsight's LLM
and refresh timeouts at 86,400 s, where this build's are 604,800 s.

The published store is built with Claude Sonnet 5.5 for every call (extraction, consolidation and pages), as Hindsight
uses one model by default; its per-operation model settings stay unset. A Claude Code user running Hindsight's local
daemon with no API key goes through its Claude Code CLI provider, whose default in this version is a Sonnet
(`claude-sonnet-4-5-20250929`); Sonnet 5.5 is the current Sonnet. Hindsight's own model leaderboard and
docs suggest little sensitivity to model size, but test no Claude model.

The published store was built in two runs. The first built the first five repositories, 10,342 calls to Claude Sonnet
5.5 in 10 h 24 min. The second restored that store as its seed and replayed the 17 new repositories (258 sessions, 4,708
Stops): 40,723 calls to Claude Sonnet 5.5, 627.9 million prompt tokens and 47.8 million completion tokens, in 54 h 56
min from launch (2026-10-20 15:01 UTC) to the last write (2026-10-22 21:57 UTC). Of those calls 104 ran on an API key
and 40,619 on Max subscription logins, with the same model, flags and prompts on every route (see `llm_route` in the
manifest). The wall time includes the subscription windows' brake pauses and a pause for a proxy restart; the lanes
retried through all of them and lost no work. The build ran with the embedder on an RTX 5070 Ti until a checkpoint at
398 of 401 sessions, then resumed from it with the embedder on the CPU (6 threads) for the last 4 h 46 min, so the
manifest's `device`, `cpu (embedder threads 6)`, names the final segment only. It took 33 hourly checkpoints, 9,435 s of
lane pauses in all. The whole store holds 401 sessions in 22 banks, 5,529 Stops, 11,310 memory units (5,191 experience
facts, 2,878 world facts and 3,241 observations), 309,074 links, 400 documents and 110 pages refreshed 6,272 times
(1,576 of them in the seed); the seed's five banks are unchanged from the published store, row for row. One extraction
call was refused by Claude Sonnet 5.5; Claude Code's refusal fallback answered it with no facts.

### claude-mem

[claude-mem](https://github.com/thedotmack/claude-mem) 13.35.0, the npm package pinned by sha256, fed by its own
Claude Code hooks. Each session is replayed hook by hook through the plugin's hook command, which hands each event to a
claude-mem worker in the same container, as on a developer's machine. claude-mem's observer, an LLM, writes
observations from the tool calls and a summary at the end of each turn.

The build runs in lanes, one per repository. Each repository's sessions are replayed on their own timeline, into a
worker of their own in a build container of their own, the lanes at once, or as many at a time as the build runs,
against the shared embedder, and each lane checkpoints whenever none of its sessions is open. claude-mem keeps its
content by project, and no project spans two repositories, so a lane replays its repository's sessions under the rules
one worker applies. It differs only in what one worker shares across repositories: the observer's two process slots and
its quota breaker, the next event that bounds a clock step, and the quiet points where the worker stops, so a session
whose observer a lane's quiet point shuts down, where one worker would idle it out while another repository's session
goes on, is marked completed up to three minutes earlier. The lanes' stores are then merged into one: SQLite's rows are
renumbered in time order across the lanes, each lane's own order kept, with the ids they hold of each other remapped,
and the full-text index rebuilt; Chroma's vectors are copied under the new ids, not embedded again, in time order; the
sync state's marks move with them. The merge checks every row and document against its lane's and fails on any
difference: rows, document texts and metadata must be equal but for their ids, and each vector within 1e-6 in every
component of its lane's. A copied vector is not bit for bit the same, since Chroma's hnswlib normalizes a cosine vector
as it adds it and the lane's was normalized already; float32 rounding moves it by about 1e-8, and the manifest's `merge`
records the largest deviation. The manifest's `lanes` lists each lane, and its counts and LLM usage add them up.

The observer is claude-mem's default: its `claude` provider, which runs Claude Code 2.1.296 (pinned by sha256) on a
Claude account, with its tier routing. Its model is Claude Haiku 5.5, the user's choice; claude-mem 13.35.0's default
is Claude Haiku 4.5. A generation that starts on Read, Glob, Grep or LS calls runs on the `haiku` alias, which this
Claude Code resolves to Haiku 5.5 as well. Chroma embeds through the shared embedder
(`CLAUDE_MEM_CHROMA_EMBEDDING_FUNCTION=openai` with `OPENAI_BASE_URL`). Everything else but telemetry stays at its
default. The manifest lists every setting that differs from a fresh install, with the doc or source line behind it, and
what Claude Code reported for every call: tokens by model, cache reads included, retries and the account's limits.

To build it, set `BILBO_EVAL_LLM_MODEL=claude-haiku-5-5` and the account: `CLAUDE_CODE_OAUTH_TOKEN`, a
subscription's token from `claude setup-token` (which carries no profile, so Claude Code knows no account email), or
`ANTHROPIC_API_KEY`. An API key also works, but it turns claude-mem's quota guard off, as for its API-key users; the
published store uses a subscription. The build needs no other LLM variable.

What the replay changes:

- claude-mem dates everything by the clock when it receives it. A small Bun preload gives the worker and every hook a
  clock that reads the time of the event being replayed, so rows carry the sessions' dates. The observer's 3-minute
  idle timer follows the same clock, so a new observer conversation starts where a real pause would have started one.
  Claude Code keeps the real clock, so the observer model is told the build's date, while claude-mem's prompts carry
  each event's own time.
- Each event waits until the observer is done with the one before. claude-mem's quota guard stops the observer near
  the account's limit (95% of the five-hour window, 93% of the week) and, live, keeps it stopped until the reset while
  the sessions go on. The build keeps it from tripping, as the other arms wait out a usage limit: before an event, it
  waits for the reset of any window within two points of the guard. The guard's 15-minute grace before a reset never
  fires, since it reads Anthropic's reset times against the replayed clock. If the guard trips anyway, its 30-minute
  breaker runs on the replayed clock: the clock steps to its end where the next event leaves room, and otherwise the
  held messages are observed later, in one generation. The account is the build's own, so the usage limits the
  developers hit in four transcripts do not stop the observer.
- claude-mem runs at most two observer processes, and an idle one keeps its slot until its 3-minute exit. A third
  waits (66 times in this corpus, in five repositories, 60 of them in cavecrew-mcp, whose 8 sessions ran side by
  side), and the clock steps to that exit under the same rule. The manifest counts the steps and the holds, one each
  time the exit falls after the next event: 3 steps and 6,017 holds, 5,792 of them in cavecrew-mcp, whose held
  messages were observed as slots came free. A lane's worker has its two slots to itself, where one worker would
  share them across repositories, so a lane keeps the waits between its own sessions; whether the clock steps to an
  exit or holds is bounded by the lane's next event rather than the timeline's.
- A transcript line Claude Code wrote again (one session re-writes its earlier history) is written to the transcript
  but fires no hook. The mem0 and ai-memory arms replay those lines.
- A session continued from another machine holds the earlier session's records at the start of its transcript. They
  are written to the transcript and fire no hook, as lines written again do, and the session keeps its own id and the
  working directory of its own first record.
- When claude-mem drops a batch itself, after a second reply that is not XML, the manifest lists it
  (`dropped_by_claude_mem`) and the build goes on.
- Each project is a minimal git checkout with its GitHub remote, worktrees under `.worktrees` and `.claude/worktrees`
  included, which is all claude-mem reads to name a project. A session that ran anywhere else, such as
  hackerspub-android's `<repo>-worktrees/<branch>` folders, go-nuts' task folders or superset-windows-arm64's
  `.superset/worktrees`, runs in a plain folder, and claude-mem names its project after that folder.
- Image-only prompts are sent, as Claude Code sends them, and claude-mem stores `[media prompt]`. The mem0 and
  ai-memory arms skip them.
- The two Cursor transcripts are left out. The hooks never see them.
- superset-windows-arm64's 14 sessions ran on Windows. They are replayed at the POSIX form of their paths,
  `C:\Users\<name>\...` as `/Users/<name>/...`, in the project folder Claude Code named after the Windows path, so
  claude-mem names their project from its checkout as it did on Windows. The `file_path`, `notebook_path` and search
  `path` of their tool calls reach it at the same form; commands, relative paths and tool results reach it as recorded.

Search is claude-mem's own: Chroma first, SQLite full text when Chroma finds nothing. It embeds a query like a
document: the `openai` function takes no query instruction, which Qwen3 would take (ai-memory sends one). A store
holds `claude-mem.db`, `chroma/`, `chroma-sync-state.json`, `settings.json` and a `manifest.json`. Serving one needs
`OPENAI_BASE_URL` and `OPENAI_API_KEY` for the embedder, and Chroma sees rows older than 90 days before the worker's
clock only when a search sends `dateStart`. claude-mem keeps only the first 4,000 characters of a prompt
(`prompt-storage.ts`), so no prompt is too long for the embedder.

`--check` reads the store as packed: SQLite's integrity and full-text tables, the counts against the manifest, every
session replayed, every row's Chroma documents, five documents embedded again, and no Anthropic credential in any file.
It then serves a copy with no LLM, and four searches in each project must find observations through Chroma.

The eval serves a copy with claude-mem's worker, the embedder and no LLM, as a later session of the question's project
reaches it. The `query` form is the MCP tool `mem_search` in guided mode, its default, where the agent picks what to
open in three calls: the index (step 1, 20 rows, the tool's default, in its search's order), the context around the
rows it picks (step 2), then the details of the rows it picks from that context (step 3). The eval's rule, the same k
as ai-memory's: step 2 picks the top 3 index rows that are not prompts (step 3 refuses prompts), and
step 3 picks those same 3 rows, `maxDetails` 3, the tool's default. The context then holds the details first, each
its id, title and text as the tool renders them, then the index lines of the rows not opened; the step 2 context
lines, titles of the picked rows' neighbours, are left out. The `prompt` form is the SessionStart injection, `/api/context/inject` with `platformSource=claude`
as the hook asks for it: the project's last 50 observation titles, its last 10 sessions and the latest summary, the
same text for every question of a project, without the fixed usage instructions the hook appends. The hook that sees
the prompt searches with it only when `CLAUDE_MEM_SEMANTIC_INJECT` is on, which is off by default and marked
experimental, and the store keeps the defaults. Both forms scope to every project key the manifest's `projects`
lists for the repository, the key with the most sessions (its main checkout's) as the primary.

`mem_search` sends no `dateStart`, so Chroma sees only the 90 days before the worker's clock. A Bun preload (the
build's `clock.js`) sets that clock to the repository's last event, so the window ends where a session right after
the last one would see it end, and a run's results do not depend on the day it runs. Evidence older than that window
reaches the tool only through the full-text fallback, which runs when Chroma finds nothing: 34 of the 143 answerable
questions, in readaloud, port-cli and bosarsalog, have evidence more than 90 days before their repository's last
session.

In the first full run, in auto mode (20 index rows, 5 details picked by title words), all but 6 of the 143 `query`
searches came back with details, and those 6 with index lines. The `prompt` form scores 4%: the SessionStart text lists a project's latest work, which a question about an earlier
decision or step seldom is.

The published store is built with Claude Haiku 5.5 (`claude-haiku-5-5`) through claude-mem's own `claude` provider on a
Claude Max subscription, as its users run it: the bug reports since June 2026 that state a provider name `claude` most
(41 of 55). Those that name a model name Haiku 4.5, claude-mem's default, most (12 of 20, the rest Sonnet); the user
chose Haiku 5.5, released after them. claude-mem's interactive installer preselects its paid hosted observer instead,
which a build cannot reproduce. A first route,
through an OpenAI-compatible gateway that runs `claude -p` for each call, was dropped. It flattened the observer's
conversation into one prompt, and Haiku 4.5 went on to write invented turns of the session, which reached the store.
Claude Sonnet 5.5 on the same route wrote none, but each call resent the whole conversation with nothing cached, about
43,000 prompt tokens a call, one to two weeks of a Max 20x subscription for the full corpus.

The published store was built in 22 lanes, 12 at a time, with the embedder on an RTX 5070 Ti, in 13 h 57 min of
lanes (the last, cavecrew-mcp's, alone for its final 5 h) and a 4-minute merge: 67,811 calls to Claude Haiku 5.5,
2.84 billion prompt tokens (91% read from the cache) and 49.1 million output tokens, with no usage-limit wait. It
holds 36,736 observations, 3,879 summaries, 4,630 prompts and 60,365 tool calls from the 401 sessions, and 244,341
Chroma documents. 80 observations carry a malformed type, Haiku's XML running on, as claude-mem parsed it.

### mempalace

[MemPalace](https://github.com/MemPalace/mempalace) 3.10.0, fed by its own Claude Code plugin hooks. Each session is
replayed hook by hook into `mempalace hook run`, as Claude Code calls the plugin's Stop, PreCompact and SessionEnd
hooks, with the transcript as Claude Code had written it by then. The hooks decide what to keep: every 15 `user`
records of the transcript (tool results count) and at the end they write a diary checkpoint, and with each save, and
before a compaction, they mine the whole transcript again into the `sessions` wing, in drawers of up to 800
characters. The replay models an independent MemPalace installation for each repository: each repository has a palace
of its own, and the palaces are merged into one store at the end.

On top of the hooks it runs `mempalace sweep`, which MemPalace's README recommends "periodically" for per-message
recall: at each quiet point, once for every transcript that ended since the last one. It stores one drawer per `user`
and `assistant` message, whole, with no wing and no room, so a search filtered by wing does not see them.

It is set up the way its docs set up a Claude Code user: the marketplace plugin with its defaults, the embedder swapped
for the eval's through MemPalace's OpenAI-compatible embedding setting, and no LLM, since the plugin's silent save
mode, the default, computes everything from the transcript. The plugin's `/mempalace:init` is not run: it writes project
entity files and config defaults that neither mining nor search reads. The manifest lists every setting that differs
from a fresh install, with the doc or source line that asks for it.

The build runs in lanes, one per repository. Each repository's sessions are replayed on their own timeline, into a
palace of their own in a build container of their own, as many lanes at a time as the build runs, against the shared
embedder, and each lane checkpoints whenever none of its sessions is open. A lane runs MemPalace's hooks, mines, diary
and sweeps over its repository's sessions as one palace runs them. It differs from one palace for every repository
only in what that palace shares across them: the hallways, which MemPalace counts over every transcript drawer of the
`sessions` wing after each mine, so a lane's link only entities that occur together in its own repository's drawers;
the check a mine makes before filing a conversation already filed under another path, which matches nothing in this
corpus, across repositories or within one; and the quiet points, which come whenever none of the repository's own
sessions is open rather than none of any repository's, so a transcript is swept sooner after its session ends and its
sweep drawers are dated then.

The lanes' palaces are then merged into one. Every drawer is copied with its id, document, metadata and vector, not
embedded again, into a fresh palace that MemPalace's own `get_collection` creates, 1,000 at a time as its miner files
them. Each lane's drawers keep the order they entered its palace, and the next drawer is always the lane head with the
earliest `filed_at`, a tie going to the earlier lane. That order is the same for the same lanes, but it is not sorted by
time, since a lane's own times are not: each hook, mine and sweep runs its own clock. No drawer id can be in two lanes:
a transcript drawer's id hashes its transcript's path, which names its session; a sweep drawer's names its message's
session and uuid; a diary drawer's hashes its checkpoint, which names its session; and no session or message is in two
repositories. The merge fails on a shared id all the same, and it checks every drawer against its lane's: ids, documents
and metadata must be equal, and each vector within 1e-6 in every component of its lane's. A copied vector is not bit for
bit the same, since Chroma's hnswlib normalizes a cosine vector as it adds it and the lane's was normalized already;
float32 rounding moves it by about 1e-8, and the manifest's `merge` records the largest deviation. `hallways.json` holds
each lane's hallways as its palace computed them, lane after lane, so a pair of entities two repositories share is
listed once for each; MemPalace reads the file as a list. The write log holds every lane's lines in the same kind of
order, by their timestamps, and the config and the embedder identity, the same in every lane, are copied. The manifest's
`lanes` lists each lane with its counts and where its hallways start, and the store's counts add them up.

Each lane's events, and so its embeddings requests, run in a fixed order, but the lanes' requests reach the shared
embedder interleaved in an order that varies from run to run. With llama.cpp's prefix reuse, which MemPalace's requests
get as dense's would without its sentinel, a vector can differ slightly from the same lane replayed alone, so a store
built in lanes does not reproduce its vectors bit for bit. The merge copies the vectors the lanes got. Measured on 24
sessions of six repositories run six at once on the GPU, against each repository replayed alone: about 88% of the
vectors were bit-identical and the rest differed by less than 6.4e-3 in any component, at a cosine of 0.9994 or more,
closer than a CPU and a GPU embedding of the same text (down to 0.9976, measured for dense). Everything else was equal
but for the seconds each step's clock adds.

The merged palace's vector index is built fresh, in the merge's order, where each lane's grew through MemPalace's
refiles: a mine files a transcript whole again, so most elements of a palace's index are deleted ones. In one
experiment, on the first five's store (60,269 drawers), rebuilding did not remove the misses: a drawer's own vector
did not find it among the first three hits for 606 drawers in MemPalace's own index, and for 621 to 925 in fresh
indexes of the same drawers, since Chroma does not build the same graph twice. For this store the effect is measured,
not assumed: the manifest's `merge.reach` and each lane's `reach` give it.

What the replay changes:

- Each hook runs under libfaketime at the time its event happened, and each sweep at the time of the last event
  before its repository's quiet point, so the dates MemPalace files (`filed_at`, the diary checkpoints) are the
  session's, in UTC, not the build's. `authored_at` is MemPalace's own: the transcript's latest timestamp.
- The plugin's mine runs detached in the background on a developer's machine; the build waits for each one, so no save
  is ever skipped because an earlier mine of the transcript is still running.
- An input longer than the embedder's context goes to the sweep's embedder cut to its first tokens, as MemPalace's own
  embedders cut at 2,048 or 256 tokens, and the drawer keeps the whole message. The manifest says where the limit is
  and how many inputs were cut. The hooks, their mines and the diary are far under the context and are not cut.
- The sweep waits up to an hour for each embeddings request instead of MemPalace's 120 s, which a CPU embedder needs.
  The full store is meant to be built on a GPU: the sweeps alone would take about 52 hours on a laptop CPU.
- The embedder identity is recorded with `mempalace palace set-embedder`, as MemPalace asks on every open of a palace
  its hooks created.
- Each session ends once, at its last line. A session resumed after an exit does not get the SessionEnd that exit
  fired, so a few diary checkpoints and mines are missing; the final drawers are the same.
- The two Cursor transcripts are left out. The hooks never see them.
- superset-windows-arm64's 14 sessions ran on Windows. They are replayed at the POSIX form of their paths,
  `C:\Users\<name>\...` as `/Users/<name>/...`, in the project folder Claude Code named after the Windows path.
- A session continued from another machine (`claude --teleport`) starts at its own first record, under its own id and
  working directory; the history it brought arrives with its first hook and fires none.
- What a live agent saves through MemPalace's MCP tools is not reproduced: the corpus agents never had it, so the
  knowledge graph stays empty. `mempalace mine --extract general` is off: it adds drawers beside the exchange ones and
  the hooks never run it.

What MemPalace keeps from a transcript is its own. Before chunking, its normalizer drops thinking blocks, omits the
results of Read, Edit and Write, keeps the first and last 20 lines of Bash output and 20 Grep or Glob matches, cuts
any other tool result to 2,048 characters and turns each tool call into one line. Its chunker drops the lines after a
`---` rule inside a turn, and cuts a transcript with fewer than three lines starting with `>` by paragraph instead of
by exchange. The sweep keeps each message whole, with tool inputs and results in full.

Search is `search_memories`, MemPalace's blend of cosine similarity and BM25 over the top vector candidates. A store
holds the palace directory (ChromaDB), `hallways.json`, the config directory with MemPalace's write log and a
`manifest.json` with the versions, settings and counts. Open it with the same `MEMPALACE_EMBEDDING_*` settings as
the build: MemPalace refuses a palace under another embedder kind, but opens it silently under another model id.

`--check` opens the store with the embedder and no LLM. The embedding function must be MemPalace's OpenAI-compatible
one with unit vectors of 1,024 dimensions, and the counts by kind, wing and room must match the manifest. The sessions
must be the first ones of the corpus, each with the chunks MemPalace's own normalizer and chunker make of its
transcript, dated with its latest timestamp and filed within its time, and with one sweep drawer per message. Every
drawer must carry the metadata MemPalace writes. Up to five transcript drawers, a diary drawer and two sweep drawers
(one cut, when the build cut any) embedded again must agree with their stored vectors at a cosine of at least 0.99.
Four searches in the `sessions` wing, in each diary wing and in none must find drawers, and an unfiltered search must
return a sweep drawer; a diary wing may come back empty only when none of its drawers is found by its own vector
either. The hallways must be what MemPalace's hallway count makes of each lane's transcript drawers, lane after lane,
and each lane must hold as many drawers of each kind as the manifest's `lanes` says. The write log must hold every
diary write. The check also prints how many drawers the index does not reach, as above.

The published store was built with the embedder on an RTX 5070 Ti in 4 h 41 min: 22 lanes, six at a time, for
4 h 29 min, then a 12-minute merge, with 2,485 mines and 401 sweeps over the 401 sessions (the two Cursor transcripts
left out). It holds 245,915 drawers, 65,131 from the transcripts, 178,158 from the sweeps and 2,626 from 2,338 diary
checkpoints, and 247,509 hallways. The sweeps cut 1,688 of their 179,228 inputs to 8,190 tokens, the longest from
1,991,252. In the merged index, a drawer's own vector does not find it among the first three hits for 9,299 drawers
(3.8%), as the merge measured it.

The eval searches as a developer with one palace per repository would. The merge records no repository on a drawer,
and `search_memories` filters only by wing, room or one source file, so the store's palace is split back into a palace
for each repository the questions name: a transcript or sweep drawer goes with the session its transcript path names,
a diary drawer with the session its checkpoint names. Each drawer is copied with its stored vector, not embedded again,
in the order its lane filed it, into a fresh palace that MemPalace's `get_collection` creates, with the store's
embedder identity; each repository must get as many drawers as its lane in the manifest. Filtering the merged palace
instead would not give the same ranking: BM25's IDF is computed over the candidate pool, which would hold other
repositories' drawers. Both forms call `search_memories` as `--check` does, with the default `vector` candidate
strategy (cosine, then BM25 over the top vector candidates; the plugin has no prompt hook, so the prompt is searched
as a query), no wing and no room, so the sweep drawers are searched too. It returns 100 hits, the MCP tool's most
instead of its default 5, so the budget fills. A hit reads as its drawer's text and the date MemPalace filed it.

### auto-memory

The memory files the developers' own Claude Code wrote during the recorded sessions, extracted from the transcripts.
Nothing here runs Claude Code or calls a model. The main model's successful `Write`, `Edit` and `MultiEdit` calls on a
file under `.claude/projects/<key>/memory/`, and its Bash commands that touch one, are applied in the order they took
effect to that project's memory directory, under the name the developer's machine used. A memory path written on
Windows, `C:\Users\<name>\.claude\projects\<key>\memory\` or `/c/Users/<name>/...` from Git Bash, is read the same
way, under the key Claude Code gave the Windows path. Each project's memory starts empty, as for every arm, and the two
Cursor transcripts are left out: Claude Code never saw them.

A recorded Bash command is never run. `replay.py` replays it one statement at a time, the way the shell would have:
`cat`, `echo`, `printf` and `tee` with their redirections and heredocs, `rm`, `mv`, `cp`, `sed -i` with one `s`
command, and Python scripts (`python3 -c`, or a heredoc to `python3 -`), which it evaluates over strings, lists and
file reads and writes only. A statement after a failed `&&` does not apply. When the recorded command failed, its last
list, the one whose exit status Claude Code recorded, is held back. A write it cannot follow is skipped as
`bash_unparsed`, and the manifest lists each one under `unparsed`.

Whenever the transcript shows a whole memory file, the file is set to what it showed, and later operations apply on
top. The transcript shows one in three ways: a `Read` of all of it, an `Edit`'s original file (Claude Code records it
with the result), or a lone `cat` of it between lines the same command echoed. This brings in memory written before the
recordings and changes no tool call shows: Claude Code's own saves, and the frontmatter it adds to a file after a
`Write`. A `Read` of part of a file, and a `cat` whose output cannot be told apart from the commands beside it, are
counted under `unparsed.reads`.

Why recorded writes and not a replay: what the corpus holds is the main model's own memory writes, in 68 sessions,
and 6 `memory_saved` entries, all in neuralips26 (Claude Code 2.1.84 to 2.1.92, "Improved"), which name files Claude
Code wrote outside the main model's tool calls but not their content. The manifest counts those under
`unrecorded_saves`. Their content reaches the store only where a later snapshot shows it. There is no "Saved N
memories" or "Improved N memories" message and no `relevant_memories` attachment in any session. On the accounts this
eval runs on, background memory extraction, auto dream and the recall selector are switched off server-side. Running
a current Claude Code over the transcripts would measure a setup none of these developers had.

What the store holds, from the manifest:

- 544 operations: 253 writes and 291 snapshots.
  - Writes: 218 applied (106 edits, 103 writes, 6 appends, 3 deletes; 29 of them from Bash). 18 failed when recorded
    and are not applied. 11 are `Edit`s on a file the store does not hold and whose original the transcript does not
    record (`edit_file_unknown`), and 6 are Bash appends or Python edits to such a file (`bash_file_unknown`).
  - Snapshots: 98 set a file (29 new, 69 corrected) and 193 found it already as shown.
- No Bash write is left unparsed. 10 reads are unusable: 6 `Read`s of part of a file and 4 `cat`s beside other output.
- 100 files in 19 repositories: neuralips26 16, readaloud 13 (11 under its project, 2 under the home directory's key),
  superset-windows-arm64 13, hackerspub-android 8 (5 under its project, 3 under worktrees' keys), cavecrew-mcp 7,
  openclaw-skills 6, Cakebrew 5, go-nuts 5 (3 and 2 under the keys of two task directories), linear-cycle-drain 4,
  MiscMetabar 4, contoso 4, wakil 3, eldios-dotfiles 3, entire-graph 2, pablo-companion 2, port-cli 2, and iptvnator,
  bosarsalog and safecast-map-MCP 1 each. content-factory, kimi-cli and arosenfeld2003-cli have no memory, so their
  directories are empty.
- Written by a mix of models and Claude Code versions, per applied write in `manifest.json`: `claude-fable-5` 66,
  `claude-opus-5` 46, `claude-opus-4-6` 36, `claude-opus-4-7` 28, `claude-opus-4-8` 22, `claude-sonnet-4-6` 14 and
  `claude-sonnet-4-5` 6, across Claude Code 2.1.37 to 2.1.252. They are not today's model and prompts.
- Files keep the dates their authors wrote, not the build's.

Auto memory has no search: Claude Code loads `MEMORY.md` into every session, up to its first 200 lines or 25,000
characters, and the model reads topic files when it chooses to. The eval's rule stands in for that choice with no
model: for each project key of the question's repository, the main checkout's first (the directory most of its
sessions start in) and the others by name, `MEMORY.md` as loaded; then every topic file of those keys, ranked for the
form's text by BM25 (Okapi, k1 = 1.2, b = 0.75, lowercased runs of letters and digits, no stemming, no stopwords) over
what the model sees before it opens one: the file's name and the lines of the loaded `MEMORY.md` that link it. Ties
keep the old order, the keys' order, then `MEMORY.md`'s links, then by name. Each file opens with its full memory
path, `~/.claude/projects/<key>/memory/<file>:`. The two forms now differ, each ranked by its own text. Every topic
file stays in, as if the model read them in that order until the budget ran out, because the store's `MEMORY.md` is
often missing, and a file under a key with none is ranked by its name alone: linear-cycle-drain,
contoso, neuralips26, wakil, eldios-dotfiles, entire-graph, cavecrew-mcp and superset-windows-arm64 have topic files
and no `MEMORY.md`, likely the index writes Claude Code made outside the main model's tool calls. Every key of the
repository counts, worktrees and the home directory included, because go-nuts's memory is only under its task
directories. No `MEMORY.md` here comes near 25,000 characters (the largest is 4,114), so the budget cuts only topic
files, in readaloud, neuralips26 and superset-windows-arm64.

A store holds each project's memory directory and a `manifest.json` with the counts per project (operations applied,
skipped by reason, files, bytes) and, for every operation, its session, time, tool, file, outcome and the Claude Code
`version` and assistant `model` recorded on the entry that made the call. The build needs no LLM and no credential.

`--check` reads the store as packed, with no LLM: every memory file against the manifest's hashes, `MEMORY.md`'s size
and links and the topic files' frontmatter against the manifest's numbers, and the per-operation provenance against
its counts.

## The questions

`questions/questions.jsonl` holds the questions, one per line, each about one of the twenty-two projects. A question asks
for something the project's sessions settled and its files do not show: what the developer decided, was told, tried
or left open. Its answer is a list of facts, each pointing at the session lines that state it. It comes in two forms:
the prompt a developer would type in a later session, and the search an agent would run for it. Each answerable
question also has a query variation, the same two forms in other words, for the robustness test of
[Query variation](#query-variation).

The questions fall in seven classes, such as the state of a piece of work or a decision and its reason, weighted by
how often real memory queries ask for each. They are committed, not published, and a committed question's wording
and facts are frozen; `vary.sh` writes each question's variation into the same file.
[questions/methodology.md](questions/methodology.md) has the classes, the fields and how the questions are made.

Two questions lean on the two Cursor transcripts, which every hook-fed arm leaves out: `port-cli-061` is answerable
only from them (session `1db8024f`, both facts), and `port-cli-001` partly (f3 and f4). A hook-fed arm cannot score on
those facts; bm25, dense, bilbo and the controls read every transcript.

## Running the eval

To score an arm's store against the questions:

    evals/retrieval/scripts/eval.sh mem0

The script takes the arm's store from `dataset/`, or downloads the pinned one. It builds none: a store that is not
published, such as bilbo's, is built first with `build-store.sh`. It restores the store into fresh services, and then
for every answerable question it:

1. **Searches** once per form (`query` and `prompt`) with `arms/<arm>/search.py`, in the question's project alone
   for every arm but bilbo ([bilbo](#bilbo)). A store of every project is split by project at search time where the
   tool does not scope by project itself; each arm's section says how.
2. **Packs** what the search returned, in the tool's order and separated by blank lines, into 4,000 tokens counted
   with tiktoken's `o200k_base`, separators included, cutting the result that does not fit.
3. **Judges** each distinct context: Claude Opus 5.5, through `claude -p` on a Claude subscription, marks each fact
   and each older value present or absent. A question's two forms that returned the same text share one verdict,
   and when the judge writes prose before its JSON reply, its last verdict object counts.
4. **Scores**: a question's score is the share of its facts present, and `misled` counts a question whose older
   value is present while the fact that replaced it is not. The headline weights the class means by
   `questions/classes.json`, on the `query` form, with the `prompt` form beside it.

Two controls are judged once and shared by every arm: `gold`, the evidence lines, and `random`, random lines of the
same project at the same budget.

The judge runs with `--safe-mode`, at medium effort, with no variable of the caller's but `HOME`, `USER`, `PATH`,
`LANG` and `TMPDIR`, and with prompt caching off, in an empty folder: the user's `CLAUDE.md`, memory and plugins stay
out of its prompt. About 600 tokens of
Claude Code's own remain around it, the folder's path, the date and the account's email among them.

Searching the question's project alone slightly flatters a tool whose store a developer shares across projects,
such as Graphiti: other projects' facts do not compete for the budget. bilbo's rows with no scope show what that
competition costs.

Searches, contexts and verdicts are kept in `~/.cache/bilbo-evals/retrieval/eval` (under `BILBO_EVALS_CACHE` or
`XDG_CACHE_HOME` when set), so a rerun repeats no search and no judge call already made. A verdict is reused only when
the judge that gave it ran as the judge runs now (`JUDGE` in `scripts/judge.py`, kept in each row). `--questions
id,id` or `--limit N` runs a few questions; `--jobs N` sets the judge calls at once (default 4). `search.py` is not
part of the store's key but is part of the run's: a changed adapter searches again, and a changed
`scripts/controls.py` rebuilds the controls. `--driver DIR` and `BILBO_EVAL_ROWS` make an arm's other rows, which only
bilbo has ([bilbo's rows](#bilbos-rows)).

Two gates check the judge. They are commands of their own: `eval.sh` runs neither, and the audit samples runs that
are already judged.

    evals/retrieval/scripts/gates.sh [stress|audit]

`gates.sh` first runs the bilbo arm's `selftest.py` and stops when it fails; `--jobs N` sets the judge calls at
once.

- **Stress test** (`scripts/stress.py`): the gold of the answerable questions must score at least 0.95 on average. 60
  contexts each leave out one fact whose evidence lines no other fact shares, and 20 put an older value's gold in
  place of the fact that replaced it (one more shares its evidence lines with that fact and is skipped); the judge
  must mark the missing fact absent in at least 90% of each, and for a swap the older value present too. Facts read as
  their evidence quotes, not the gold's windows, since a window around one fact's quote often restates its neighbour.
  40 questions read another project's gold, which must score 0.05 or less on average. The gold is the same control
  `eval.sh` judges, so they share verdicts.
- **Audit**: `gpt-6.1-sol`, through `codex exec`, re-judges 150 of the Opus verdicts in the arms' newest cached runs,
  blind, with the same prompt, spread over the arms, the classes and verdicts with and without a present item. Cohen's
  kappa over their marks must be at least 0.75. Codex runs with a `CODEX_HOME` that links only `auth.json`, so the
  user's AGENTS.md, hooks and plugins stay out, as hooks do for `claude -p`.

Reports land in `~/.cache/bilbo-evals/retrieval/eval/stress-*/stress.json` and `audit-*/audit.json`, with every miss
and disagreement listed.

The read rules of ai-memory, claude-mem and auto-memory (each arm's section) stand in for an agent that searches,
then opens what looks best. A check runs a real agent on the same questions and compares:

    CLAUDE_CODE_OAUTH_TOKEN=... evals/retrieval/agent/run.sh ai-memory

`agent/run.sh` runs `eval.sh` on the 20 questions of `agent/questions.txt` (all seven classes, eleven projects), then
Claude Code 2.1.296 with `claude-sonnet-5-5` (`BILBO_EVAL_AGENT_MODEL`) inside the arm's search container, on a
subscription token from `claude setup-token`.

- **What the agent gets**: the question's `prompt`, and the tool as a Claude Code user has it: ai-memory's MCP
  server and its instructions; claude-mem's `mem_search` and its mem-search skill; auto memory, with the main
  checkout's `MEMORY.md` loaded and Read, Glob and Grep on its memory folder. It has no other tool and no code.
- **Its budget**: it is told it may read about 4,000 tokens, and a PreToolUse hook refuses its calls once the tool
  results reach that, estimated at 4 bytes a token.
- **Its scope** stays the eval's: a proxy pins each MCP call to the question's projects, as `search.py` scopes
  them, so the agent picks its words, its calls and what it opens, never the projects.

What it read, in order, is packed into 4,000 tokens and judged like any context, and `agent/compare.py` sets it
beside the rule's `query` form: the paired score difference with a bootstrap interval, what each opened, and how the
agent searched. The rows and the comparison stay in the cache, in `eval/agent-<arm>-<store key>-<agent key>`. What
the check found is in
[The read rules against a real agent](#the-read-rules-against-a-real-agent).

The prompt writer used the developer's own words for each subject (`questions/methodology.md`, step 6), so the
questions share vocabulary with the sessions, which may favour a keyword search: Lee, Chang and Toutanova (ACL 2019,
arXiv:1906.00300) found that "on datasets where the questioner already knows the answer, a traditional IR system such
as BM25 is sufficient". A query variation asks each answerable question again in other words, the robustness test of
Penha, Câmara and Hauff ("Evaluating the Robustness of Retrieval Pipelines with Query Variation Generators", ECIR
2022, arXiv:2111.13057). It keeps the topic words a developer would type, so it tests how a question is framed, not
the vocabulary it shares with the sessions:

    evals/retrieval/scripts/vary.sh [--keep-list]
    evals/retrieval/scripts/eval.sh <arm> --variation
    uv run --project evals/retrieval/scripts python evals/retrieval/scripts/variation.py \
      evals/retrieval/questions/questions.jsonl evals/retrieval/questions/classes.json out.json \
      bm25=<run>,<variation run> dense=<run>,<variation run> ...

- `vary.sh` writes each answerable question's `wording.variation` (`questions/methodology.md`, Query variation).
  `--keep-list` only prints the terms each variation must keep, and `--redo id,id` makes those rows' variation again
  with new calls.
- `eval.sh <arm> --variation` searches with the variation, in a run dir keyed by its text, and keeps the exact text
  searched in the run's `searched.jsonl`. The judge still reads the original question, so only what the search
  returns changes. The run starts its judge cache from the cached run of the same store and search, so a context
  the search returned again keeps its verdict; for claude-mem's `prompt` form, which ignores the text, the drop is
  zero by that reuse.
- `variation.py` first checks that each pair of runs is the same arm, store and search, on the questions and the
  variation as they are, and that no run's scores were judged against other facts than the questions hold. It then
  sets each arm's drop against the first arm's, with 95% intervals from 10,000 resamples of the questions within
  each class and relative drops beside the absolute ones, on all the questions and apart on three strata: the
  framing-only ones, whose every topic word had to be kept, the rest, and the under-reworded ones, whose variation
  changed only function words.

The rule, set before any variation run: on `query`, the primary form, bm25's drop is at least 5 points larger than
each other arm's, with the 95% interval of the difference above zero. `prompt` is secondary and reported the same
way, without claude-mem. The outcome is in [Query variation](#query-variation).

`--rerun LABEL` searches an arm again in a run dir of its own, `<run>-rerun-LABEL`, and leaves the cached run as it
is. Like a driver's run or a variation's, it starts its judge cache from the cached run of the same store and
search, so only a context that changed is judged again. A run dir's name is
`<arm>-<store>-<search>[-driver-<d>][-variation-<v>][-rerun-<label>]` (`judged.py`'s `run_parts` parses it, and
`python judged.py names` checks it).

A search stopped by an error or a signal keeps the rows it wrote: `build-store.sh` adds them to the run's
`search.jsonl` when it ends. After a `kill -9` or a reboot no trap runs, and `eval.sh` moves the rows with
`build-store.sh <arm> --salvage` before it lists the questions to search, so running the same command again searches
only the rest. A check or a search holds a lock on the arm's check state for as long as it lives, even if killed;
`--salvage` takes the rows only when it can take that lock and no container of the arm's search project runs, and
otherwise says why and fails, so `eval.sh` stops instead of searching twice. A second search of the same arm (a
variation run and a `--rerun` of one arm included) is refused the same way.

Not built: the answer run (and with it the no-answer questions), the 16,000-token sensitivity run, and a paired
comparison of two arms' headlines with its interval.

## Results

A score is the share of a question's facts found in what an arm returned, over the 143 answerable questions. `query`
is the headline, `prompt` stands beside it, and the class columns are on `query`. `misled` counts the questions, of
the 17 with an older value, that got the older value on `query` without the fact that replaced it. Each row links its
file in `results/`, a copy of the score file its run wrote, which names the row's store and search.

Questions per class: overview 27, status 21, decision 16, rules 15, procedure 26, fact 18, refind 20.

### Scoreboard

Every arm at 4,000 tokens, sorted by `query`. The rows were judged on four days by two judges, and each row says
its own: read [The judge](#the-judge) before setting a row of one day against a row of another.

| Arm | Run | Judge | overview | status | decision | rules | procedure | fact | refind | `query` | `prompt` | misled |
|---|---|:-:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| [bilbo 1.0.0 with AI notes, `--in`](results/bilbo-notes-in-4000.json) | 2026-12-02 | 2 | 60% | 68% | 94% | 75% | 70% | 78% | 85% | **73.4%** | 74.0% | 1 of 17 |
| [bilbo 1.0.0 with AI notes](results/bilbo-notes-4000.json)‡ | 2026-12-02 | 2 | 58% | 58% | 94% | 75% | 66% | 64% | 85% | **69.6%** | 68.4% | 1 of 17 |
| [bilbo 1.0.0, `--in`](results/bilbo-in.json) | 2026-12-01 | 2 | 45% | 48% | 86% | 77% | 65% | 75% | 82% | **64.9%** | 67.7% | 5 of 17 |
| [bilbo 1.0.0](results/bilbo.json)‡ | 2026-12-01 | 2 | 43% | 48% | 86% | 77% | 52% | 69% | 75% | **62.2%** | 58.7% | 4 of 17 |
| [hindsight](results/hindsight.json) | 2026-11-06 | 1 | 65% | 71% | 72% | 54% | 49% | 44% | 85% | **61.5%** | 63.5% | 3 of 17 |
| [bm25](results/bm25.json) | 2026-12-01 | 2 | 40% | 44% | 84% | 69% | 62% | 78% | 72% | **61.1%** | 63.3% | 3 of 17 |
| [dense](results/dense.json) | 2026-11-05 | 1 | 30% | 46% | 61% | 42% | 68% | 50% | 55% | **46.9%** | 49.6% | 6 of 17 |
| [ai-memory](results/ai-memory.json) | 2026-11-05 | 1 | 47% | 38% | 44% | 56% | 22% | 44% | 20% | **42.8%** | 43.0% | 5 of 17 |
| [mem0](results/mem0.json) | 2026-11-06 | 1 | 49% | 25% | 51% | 37% | 48% | 17% | 25% | **39.2%** | 40.7% | 4 of 17 |
| [mempalace](results/mempalace.json) | 2026-11-06 | 1 | 25% | 24% | 55% | 30% | 44% | 61% | 48% | **38.1%** | 38.7% | 6 of 17 |
| [graphiti](results/graphiti.json) | 2026-11-05 | 1 | 36% | 34% | 47% | 21% | 37% | 50% | 75% | **38.1%** | 42.2% | 2 of 17 |
| [claude-mem](results/claude-mem.json) | 2026-11-05 | 1 | 18% | 25% | 52% | 20% | 35% | 44% | 42% | **30.9%** | 4.0%† | 2 of 17 |
| [auto-memory](results/auto-memory.json) | 2026-11-05 | 1 | 0% | 0% | 0% | 40% | 29% | 17% | 0% | **11.9%** | 11.9% | 0 of 17 |

† claude-mem's `prompt` column is its SessionStart injection, the same text for every question of a project, not a
search with the prompt ([Caveats](#caveats)).

‡ bilbo's two rows with no scope search one store of all 22 projects, so other projects' sessions compete for their
4,000 tokens. Every other row searches the question's project alone, bilbo's rows with `--in` among them.

The two rows with AI notes search the store that also holds the notes `bilbo derive` wrote with Claude Sonnet 5.5,
and pack 2,500 tokens of chunks and 1,500 of notes: 4,000 in all, as every row. The split is about the proportion of
recall's two defaults and was fixed before the rows were judged. It is not blind to these questions: of three splits
of 4,000 that a count with no judge tried on them on 2026-11-19, it was the best, by under a point.

The rows labelled bilbo 1.0.0 are of a build of `2f1ce86`, which says `bilbo 0.0.0`: the version was set 43 commits
later, at the tag `v1.0.0`. bm25's row is of 2026-12-01 so that bilbo has a row judged
beside it: the same published store and search as its row of 2026-11-05, which is in [History](#history).

### The judge

Claude Opus 5.5 judged every row with one prompt, in two setups. `gold` and `random` are the two controls as each
judge marked them for the scoreboard's rows: the evidence lines, and random lines of the same project, packed to
4,000 tokens like an arm.

| Judge | Ran | Setup | `gold` | `random` |
|:-:|---|---|---:|---:|
| 1 | until 2026-11-17 | `claude -p` with tools, slash commands, MCP servers and hooks off. The user's global `CLAUDE.md` still reached every prompt. | 100% | 1.9% |
| 2 | from 2026-11-17 | The same with `--safe-mode`, which keeps that file and the user's memory out, with effort pinned at medium, the caller's variables cut to five and prompt caching off (`JUDGE = 2` in `scripts/judge.py`). | 99.95% | 2.2% |

Each judge passed the gates of [Running the eval](#running-the-eval) when they ran:

| Gates run | Judge | Gold, plain mean | Dropped fact caught | Swapped older value caught | Another project's gold | Audit by `gpt-6.1-sol` |
|---|:-:|---:|---:|---:|---:|---|
| 2026-11-05 | 1 | 1.00 | 58 of 60 | 19 of 20 | 0.00 | kappa 0.90 on 150 verdicts |
| 2026-11-19 | 2 | 0.999 | 58 of 60 | 19 of 20 | 0.000 | not run |
| 2026-12-01 | 2 | 0.999 | 58 of 60 | 19 of 20 | 0.000 | kappa 0.94 on 150 verdicts |

The stress gate of 2026-12-01 was judged afresh, in a cache of its own; the one of 2026-11-19 read verdicts already
kept. The audit of 2026-11-05 sampled that day's runs. The audit of 2026-12-01 sampled bilbo's row with no scope
and bm25's, and agreed on 0.97 of 408 items. No audit sampled the three rows of 2026-11-06, bilbo's row with `--in`, its
two rows with AI notes, the rows of [bilbo at its own answer size](#bilbo-at-its-own-answer-size) or a variation
run. No gate ran on 2026-12-02, when the two rows with AI notes were judged.

Two rows went to the judge twice with the same contexts, which shows how far the judge alone moves a score:

- **bm25**, the same store and search: 60.3% and 62.3% under judge 1 on 2026-11-05, 61.1% and 63.3% under judge 2
  on 2026-12-01.
- **bilbo with `--in`**, another store and binary but the same 286 contexts, under judge 2 both times: 65.7% on
  `query` on 2026-11-19, 64.9% on 2026-12-01.

A gap of about a point between two rows can be the judge alone. Two rows judged together are read by their paired
interval ([Paired differences](#paired-differences)).

### bilbo at its own answer size

`recall` hands back more than 4,000 tokens by default: 4,000 of session chunks and 2,500 of notes, and with no note
to show, the chunks take all 6,500. These four rows pack what the search returned to the same numbers of tokens,
counted with `o200k_base` as for every row, where recall counts its own with the index's tokenizer. No other arm was
run at them, so the four stay off the scoreboard: part of their gain is the larger pack. They were judged on
2026-12-01 by judge 2, with the scoreboard's rows of that day.

| Row | Store | Pack | overview | status | decision | rules | procedure | fact | refind | `query` | `prompt` | misled |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| [bilbo 1.0.0, its own answer size](results/bilbo-room.json) | `ebaf760d4d5b` | 6,500 | 51% | 58% | 90% | 84% | 55% | 78% | 78% | **68.6%** | 65.7% | 3 of 17 |
| [bilbo 1.0.0, `--in`, its own answer size](results/bilbo-in-room.json) | `ebaf760d4d5b` | 6,500 | 57% | 63% | 90% | 84% | 69% | 89% | 85% | **74.1%** | 73.2% | 3 of 17 |
| [bilbo 1.0.0 with AI notes, its own answer size](results/bilbo-notes.json) | `42317474d84a` | 4,000 and 2,500 | 61% | 65% | 96% | 77% | 66% | 75% | 90% | **73.7%** | 72.0% | 2 of 17 |
| [bilbo 1.0.0 with AI notes, `--in`, its own answer size](results/bilbo-notes-in.json) | `42317474d84a` | 4,000 and 2,500 | 62% | 71% | 98% | 77% | 74% | 83% | 92% | **76.8%** | 80.3% | 2 of 17 |

The store with notes holds the notes `bilbo derive` wrote with Claude Sonnet 5.5 on 2026-11-19, replayed from the kept
answers with no call. The notes move no chunk: in each notes row of this table the chunks' 4,000 tokens are the same
text as in the scoreboard's row without notes, in all 286 contexts. A notes row therefore differs from the 6,500 row
of the same search in one thing: 2,500 tokens of notes in place of 2,500 more tokens of chunks.

### Paired differences

The rows of 2026-12-01 and 2026-12-02 share a judge setup, so their differences are paired by question: the first
row minus the second, in points, with a 95% interval from 10,000 resamples of the questions within each class, drawn
as `variation.py` draws them. They are computed from the runs' per-question scores, which stay in the run folders:
neither those nor the script that pairs two rows is in the repo.

The rows with AI notes on the scoreboard were judged a day after the rows they are set against, with Claude Code
2.1.334 against 2.1.333. The intervals leave out the judge's own drift, about a point by the repeats of
[The judge](#the-judge): of the differences across the two days, only the `prompt` gain of the notes with `--in`
(lower bound 1.2) is close to it.

| First row | Second row | Tokens | `query` | `prompt` |
|---|---|---|---:|---:|
| bilbo 1.0.0 | bm25 | 4,000 | 1.1 (-2.3 to 4.9) | -4.6 (-9.7 to 0.5) |
| bilbo 1.0.0, `--in` | bm25 | 4,000 | 3.8 (0.9 to 7.1) | 4.4 (-0.1 to 9.0) |
| bilbo 1.0.0 with AI notes | bm25 | 4,000 | 8.5 (3.8 to 13.5) | 5.1 (-0.5 to 10.5) |
| bilbo 1.0.0 with AI notes, `--in` | bm25 | 4,000 | 12.4 (7.6 to 17.4) | 10.7 (6.0 to 15.4) |
| bilbo 1.0.0 with AI notes | bilbo 1.0.0 | 4,000 | 7.3 (3.2 to 11.7) | 9.6 (5.2 to 14.5) |
| bilbo 1.0.0 with AI notes, `--in` | bilbo 1.0.0, `--in` | 4,000 | 8.6 (4.6 to 12.8) | 6.3 (1.2 to 11.5) |
| bilbo 1.0.0 with AI notes, its own answer size | bilbo 1.0.0, its own answer size | 6,500 | 5.0 (1.0 to 8.8) | 6.2 (2.1 to 10.3) |
| bilbo 1.0.0 with AI notes, `--in`, its own answer size | bilbo 1.0.0, `--in`, its own answer size | 6,500 | 2.7 (-1.8 to 6.8) | 7.2 (3.7 to 10.8) |

At 4,000 tokens:

- **Without notes**, bilbo with `--in` is ahead of bm25 on `query`, and the interval on `prompt` includes zero. With
  no scope the two are not told apart on either form.
- **With AI notes**, bilbo is ahead of its own row without them on both forms, with a scope and without. It is ahead
  of bm25 on both forms with `--in`, and on `query` with no scope.

At 6,500 tokens the notes rows are ahead of the rows without notes on both forms with no scope, and on `prompt`
alone with `--in`: there the notes stand against 2,500 more tokens of chunks, not against nothing.

The rows of 2026-11-05 and 2026-11-06 are not paired with these: another judge marked them. [History](#history) has
one pair across judges, with what it confounds.

### History

Earlier runs, for the record. A row here is comparable with the scoreboard only through its judge and its build.

| Date | Judge | What ran | `query` | `prompt` | Record |
|---|:-:|---|---:|---:|---|
| 2026-11-05 | 1 | The first runs of the nine arms other than bilbo | below | below | `results/<arm>.json` at `47d70e4` |
| 2026-11-05 | 1 | Six of them again after the audit's fixes: the scoreboard's five rows of that day, and bm25 | bm25: 60.3% | bm25: 62.3% | `results/bm25.json` at `75d59dc` |
| 2026-11-06 | 1 | mem0, hindsight and mempalace again, on their current search: the scoreboard's rows | | | `results/` |
| 2026-11-12 | 1 | bilbo, no scope, built from `c5e85f3` | 55.2% | 54.5% | `results/bilbo-next.json` at `adc2670` |
| 2026-11-14 | 1 | bilbo, no scope, built from `db43ad3` | 58.4% | 58.2% | `results/bilbo-next.json` at `56507b1` |
| 2026-11-14 | 1 | bilbo, `--in`, the same build | 63.6% | 68.4% | `results/bilbo-next-in-repo.json` at `56507b1` |
| 2026-11-19 | 2 | bilbo's store with notes (`9cac648503d6`, built from `f4a9ee0`), `--in`: its chunks alone in 4,000 | 65.7% | 67.9% | none |
| 2026-11-19 | 2 | The same search, the chunks alone in 6,500 | 73.8% | 72.9% | none |
| 2026-11-19 | 2 | The same search, the chunks in 4,000 and the notes in 2,500 | 76.5% | 80.1% | none |
| 2026-12-01 | 2 | Six rows of bilbo and bm25 again, run at `2f1ce86` | above | above | `results/` |
| 2026-12-02 | 2 | bilbo's two rows with AI notes at 4,000 tokens in all, on the store of 2026-12-01 | above | above | `results/` |

- **The first runs** read, on `query` and `prompt`: mem0 38.3% and 40.5%, graphiti 32.3% and 33.9%, ai-memory 15.6%
  and 19.1%, auto-memory 6.3% and 6.1%, bm25 60.3% and 60.9%, claude-mem 29.8% and 3.8%, dense 47.8% and 51.2%,
  hindsight 62.5% and 63.0%, mempalace 38.9% and 42.6%. Their gold control scored 98.4%, and the audit of those runs
  gave kappa 0.93.
- **The audit's fixes** were the harness bugs, each arm scoped to the question's project, the read rules, and
  auto-memory's rebuilt store. On `query` they moved ai-memory from 15.6% to 42.8%, auto-memory from 6.3% to 11.9%
  and graphiti from 32.3% to 38.1%, and every other arm by about a point or less. hindsight's run of 2026-11-06
  searched every question again (`--rerun full`) instead of reusing an earlier search file.
- **bilbo on 2026-11-12** ran before `recall` had `--in`, the shorter header and the copy rule. `recall` was asked
  for 4,000 tokens by its own count, headers included, so its contexts held 3,380 tokens on average and none was
  cut. Without a judge, on one store a project, with `recall`'s budget lifted and no question words, that build's
  contexts were byte-equal to the bm25 arm's in 271 of 286 forms, and differed in the other 15 only in the order of
  chunks with equal scores.
- **bilbo on 2026-11-12 and 2026-11-14** ranked without the bonus for two query words in a row, which `ef68743`
  added at 0.25 (`recall.pair_weight`). No gate ran on either day, and both read the controls judged on 2026-11-12.
- **bilbo's row with no scope, 2026-12-01 against 2026-11-12**, paired as above: 7.0 points higher on `query`
  (3.3 to 11.3) and 4.3 on `prompt` (0.6 to 8.2). The difference holds the change of judge and about 600 more
  tokens of context with it.
- **Names.** The arm was named `bilbo-next` until 2026-11-30, and its earlier files say so. Two arms of bilbo
  0.19 ran on 2026-11-05 and 2026-11-06 and left the repo on 2026-11-30: their code and rows are at git `f90677e`.

### Query variation

Each arm searched again with each answerable question asked in other words ([Running the eval](#running-the-eval)):
the developer's own terms kept, the framing and the ordinary words changed. The judge read the original question, so
only what the search returned differs. The scoreboard stays on the original wording.

Eleven arms ran it on 2026-11-06, under judge 1. The tables below hold the nine still in the repo
([History](#history)), and bilbo 1.0.0 has no variation run. An arm's original is its row on the scoreboard, except
bm25's: its run of 2026-11-05, 60.3% and 62.3% (`results/bm25.json` at `75d59dc`).

**On `query` the rule fails against all eight arms, which does not show there is no effect.** bm25 drops 1.5 points
(-2.6 to 5.5), the largest `query` drop of the nine arms, though not significantly larger than any other; against
every one of the eight the interval of bm25's extra drop still reaches 5 points (upper bounds 5.0 to 8.2). What the
result supports is narrower: bm25's lead over dense and the arms below it survives a reframed question once an agent
reduces it to a keyword query.
Its own drop is also much smaller than its lead over the next arm down, dense: 13.4 points between the two headlines
of 2026-11-05 (60.3% and 46.9%), a difference of two scores with no interval.

The variation kept the topic vocabulary, so it tests framing, not the vocabulary the questions share with the
sessions. On average 98.5% of an original prompt's topic words that also occur in the answer's evidence survive, and
101 of the 143 prompts keep every topic word. The query writer then reduces both wordings to nearly the same
keywords: the variation queries share 91% of the original's terms (the prompts 74%), 38 of the 143 queries came out
identical, and bm25's packed `query` context is identical on 60. Whether bm25's lead depends on the shared vocabulary
stays open (the earlier test, below).

The query writer also changed. Codex models wrote the original queries of 28 questions (`eldi870f-003` and the rows
added in `03bb065` and `5c51ef9`), Claude Opus 5.5 every variation query, and only 4 of those 28 came out identical.
On the other 115 questions, a subset read after the runs, bm25's `query` drop is 4.1 points (0.7 to 8.0), its extra
drop has an interval above 0 against five of the ten other arms that ran that day, and the rule holds against
graphiti alone, 6.0 (1.3 to 11.8).

On `prompt`, the raw question, bm25 drops 9.0 points (3.3 to 15.1). The rule holds against five of the seven arms in
it and fails against ai-memory and mempalace; one of the five, auto-memory, is near the floor on `prompt` (12%), so it
holds against four of the other six. bm25 drops 6.2 points (-0.1 to 12.9) even on the 101 prompts that kept every
topic word, where dense gains 3.7: bm25s's English stopword list has 33 words, and "what", "did", "we", "should",
"how" or "anything" are index terms. On the varied prompts bm25's lead over
dense falls from 12.8 points (5.0 to 20.6) to 1.2 (-7.8 to 10.0), and hindsight leads bm25 by 9.3 (0.2 to 18.5).

The questions file's SHA-256 was `ab30562a3c57…` and the variation key `cf8c972429b6`; each arm's variation scores
are in `results/variation/<arm>.json`. Five variations still fail the checker and are scored as they are: four queries
leave out a tool the original query added and the developer never typed (`git`, `git stash`, `git push`, `docker
compose`; linear-cycle-drain-010, port-cli-015, port-cli-104, contoso-019), and port-cli-030's query adds "failures".
Leaving the five out moves bm25's `query` drop from 1.5 to 1.2 points. mempalace's search does not repeat: on the 38
identical queries it returned a different context for 19, every other arm for none, so its drops hold run-to-run
noise. The intervals resample questions within classes; they leave out the variation's, the judge's and the search's
own variability.

| Arm | query: original | variation | drop (95%) | relative | prompt: original | variation | drop (95%) | relative |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| bm25 | 60% | 59% | 1.5 (-2.6 to 5.5) | 3% | 62% | 53% | 9.0 (3.3 to 15.1) | 14% |
| ai-memory | 43% | 43% | 0.2 (-1.0 to 1.6) | 0% | 43% | 39% | 4.2 (1.2 to 7.9) | 10% |
| auto-memory | 12% | 12% | 0.0 (0.0 to 0.0) | 0% | 12% | 11% | 0.8 (0.0 to 2.3) | 6% |
| claude-mem | 31% | 31% | 0.1 (-1.1 to 1.3) | 0% | 4% | 4% | 0.0 (0.0 to 0.0) | 0% |
| dense | 47% | 48% | -0.8 (-3.8 to 1.5) | -2% | 50% | 52% | -2.6 (-6.3 to 0.6) | -5% |
| graphiti | 38% | 39% | -1.0 (-3.4 to 1.2) | -3% | 42% | 40% | 1.8 (-0.6 to 4.7) | 4% |
| hindsight | 62% | 63% | -1.1 (-3.0 to 0.6) | -2% | 64% | 63% | 0.9 (-1.2 to 3.2) | 1% |
| mem0 | 39% | 39% | 0.6 (-0.4 to 1.7) | 1% | 41% | 41% | -0.4 (-3.2 to 1.9) | -1% |
| mempalace | 38% | 37% | 1.3 (-1.5 to 4.3) | 3% | 39% | 37% | 2.0 (-3.0 to 7.3) | 5% |

| bm25 drops more than | query (95%) | rule | prompt (95%) | rule |
|---|---:|---|---:|---|
| ai-memory | 1.3 (-3.2 to 5.8) | fails | 4.8 (-2.2 to 12.0) | fails |
| auto-memory | 1.5 (-2.6 to 5.5) | fails | 8.2 (2.3 to 14.6) | holds |
| claude-mem | 1.4 (-2.9 to 5.7) | fails | 9.0 (3.3 to 15.1) | not in the rule |
| dense | 2.3 (-2.6 to 7.4) | fails | 11.5 (5.2 to 18.2) | holds |
| graphiti | 2.5 (-2.6 to 8.2) | fails | 7.2 (1.4 to 13.4) | holds |
| hindsight | 2.6 (-1.3 to 6.9) | fails | 8.1 (2.1 to 14.5) | holds |
| mem0 | 1.0 (-3.3 to 5.1) | fails | 9.3 (3.5 to 15.5) | holds |
| mempalace | 0.2 (-4.8 to 5.0) | fails | 6.9 (-0.2 to 14.2) | fails |

The strata are anecdotal: they are small, a class of one question gives a zero-width interval, and one question
drives their largest figures. On the 20 under-reworded questions, whose prompts changed in little but function words,
bm25's `prompt` drop is 20.8 and graphiti's 23.8, against 7.6 for ai-memory and 3.2 or less for the rest; 20.5 of
those points are iptvnator-217, the stratum's only `rules` question ("anything i should know" to "what should i
know"), which falls from 1 to 0 for both. On the 17 framing-only questions bm25's `query` drop is 0.0 and its `prompt`
drop 13.2 (2.6 to 24.1), 8.5 of them the same question. `variation.py` prints all four strata.

An earlier test the same day, on bm25, dense and hindsight, is an upper bound. Its writer had to replace every topic
word but identifiers and product names, so it renamed terms of art and the projects' own names ("worktree" to "linked
checkout"), and two blind audits, by Claude Opus 5.5 and gpt-6-astra, judged 112 and 41 of the 143 prompts
over-renamed. Under it bm25 dropped 20.3 points on `query` (13.2 to 27.6) and 43.0 on `prompt` (35.4 to 50.4), dense
6.5 and 16.9, hindsight 12.1 and 20.4. On the 72 prompts and 59 queries gpt-6-astra's audit judged plausible
paraphrases, bm25's extra drop over dense was 32.5 points (19.7 to 45.3) on `prompt` and 21.2 (9.6 to 33.3) on
`query`.

### The read rules against a real agent

The read rules of ai-memory, claude-mem and auto-memory stand in for an agent that searches, then opens what looks
best. `agent/run.sh` ([Running the eval](#running-the-eval)) ran a real agent on 20 questions on 2026-11-05, under
judge 1. The agent scored below the rule on every arm: 28% against the rule's 40% in ai-memory, 25% against 32% in
claude-mem, 10% against 15% in auto-memory. Only ai-memory's gap is outside the noise of 20 questions (-12 points,
95% interval -22 to -4).

The agent never ran out of budget. It read 600 to 1,800 tokens where the rule read 1,750 to 4,000. In ai-memory
and auto-memory it opened fewer hits than the rule (0.7 pages against 3, and 0.15 files against 1.8), and in
claude-mem about as many. Where it opened one, it was mostly the rule's first. In claude-mem it chose
`mem_search`'s `auto` mode on 27 of 32 searches, not the guided mode the rule follows. The rules
stay as they are: the scoreboard measures what each tool can give in 4,000 tokens, which is more than an agent that
stops early takes from it.

### Caveats

Read each row with these. They come from the audit of 2026-11-05, bilbo's from its runs of 2026-12-01, and each
arm's section has the detail.

- **Every arm**: each packs up to the same 4,000 tokens from its tool's own ranking, which asks most tools for more than
  their defaults give: mem0, Graphiti and MemPalace return 100 results where their tools return 3, 10 and 5 by
  default, and Hindsight recalls up to 8,192 tokens where its tool asks for 4,096. The scoreboard measures what each
  tool can give in that budget, not what a default install hands an agent. A real agent read less than the budget
  ([The read rules against a real agent](#the-read-rules-against-a-real-agent)).
- **bilbo**: its rows search one store of all 22 projects. With no scope (`bilbo`, `bilbo-notes-4000`, `bilbo-room`,
  `bilbo-notes`) a row is not like for like with the arms that search the question's project alone: of the results
  packed in the 4,000 tokens of `bilbo`, 1,078 of 1,449 on `query` and 1,061 of 1,447 on `prompt` were from the
  question's project, and 8 questions on `query` and 4 on `prompt` got no result from their own project. With `--in`
  every result is from the question's project, as for every other arm, and `bilbo-in` and `bilbo-notes-in-4000` are
  also at their 4,000 tokens. The rows with AI notes are of a store an LLM helped build, as mem0's or hindsight's are;
  the rows without are not. Every context of the two rows with notes at 4,000 holds notes, about 10 of them. No bilbo
  row has a query variation. The arm asks `recall` for 8,000 tokens and the packer cut every context of the four rows
  without notes, at 4,000 or 6,500 (3,997 and 6,494 tokens on average), as it cuts the bm25 arm's.
- **claude-mem**: `mem_search` sees only the 90 days before the repository's last session, and the 30 questions whose
  evidence all lies before that window (21 in readaloud, 5 in port-cli, 4 in bosarsalog) score 0. Its headline is
  30.9% on all 143 questions and 39.7% without those 30. The same cut moves the other arms run on 2026-11-05 and
  2026-11-06 by 3.5 points or less, in either direction (mempalace 38.1% to 34.6%, bm25 60.3% to 58.2%). Its `prompt`
  column is the SessionStart injection, not a search, so it is not comparable with the other arms' `prompt` column.
- **mem0**: the plugin's search returns 3 memories by default and at most 20, in 4,000 characters by default; the eval
  takes 100 from each lane. The plugin searches with `latest_only`, which open-source mem0 cannot reproduce: its
  history only adds, so superseded memories stay searchable here and can count as misled. Personal memories were built
  under one `user_id` for every repository, with the repository only in metadata, so mem0's extraction saw every
  repository's personal memories when it decided what to add; the effect is unmeasured.
- **MemPalace**: the row is hooks plus sweep. The plugin never runs `mempalace sweep`, and sweep drawers are 89% of
  the tokens in its packed `query` contexts and the first hit on 122 of 143 questions, so a plugin-only install would
  score differently. It also embeds with Qwen3-Embedding-0.6B, stronger than the MiniLM or EmbeddingGemma it ships
  with, which flatters a tool that ranks by embedding.
- **Graphiti**: the store was built in one group and relabelled per repository at search time. 455 of its 14,214
  entities (3.2%) were merged across repositories during the build, and their shared summaries stay. Six models
  from three vendors built it, switching by date and so by project (Gemini wrote every episode of cavecrew-mcp and
  entire-graph and most of go-nuts, wakil and contoso), so per-project and per-class comparisons are confounded. Tool
  calls and their results were never fed: of the 385 facts, 74 are evidenced only in tool calls and 82 only in tool
  results.
- **Hindsight**: the eval calls Hindsight's native recall API, not what its Claude Code integration gives an agent,
  an LLM reflect with page and observation fallbacks. The row measures Hindsight's retrieval, not the plugin's path.

## Publishing

Only the dataset's owner publishes. The script uploads archives from `dataset/` in one commit, with `dataset-card.md`
as the dataset's card, and writes their lines in `dataset.lock`; then commit `dataset.lock`. Set the token first, so
it stays out of your shell history:

    read -rs HF_TOKEN && export HF_TOKEN
    evals/retrieval/scripts/publish.sh evals/retrieval/dataset/store-mem0-<key>.tar.zst

It refuses a trial, a stale store, or a store whose manifest does not match its name. Building never uploads.

## Credits

The sessions come from SWE-chat (Baumann et al., *SWE-chat: Real-World AI Coding Sessions in the Wild*, COLM 2026),
released under ODC-BY 1.0.
