# Concepts

This page names the words bilbo uses and shows how its parts fit, so the guides make sense. Each part links the guide that uses it.

In the diagram, your agent reaches `bilbo` through the plugin. The follows and the timer feed it. The provider is reached by `bilbo derive`, when AI notes are on.

```mermaid
flowchart LR
  agent[Agent] --> plugin[Plugin: hook and skills]
  plugin --> cli[bilbo CLI]
  follows[Follows: sessions and notes folders] --> cli
  timer[Refresh timer] --> cli
  cli --> store[Store]
  cli --> index[Index]
  cli -.->|optional| provider[Provider behind derive]
```

## Store

The store root holds the sealed segments. New records go to `open.seg` in the state folder until a run seals it into a segment. The cache folder holds the catalog and the search index, which bilbo can make again from the store. The reference says: "Nothing is ever taken out of the store: an entry outlives its file". See [Folders](reference/configuration.md#folders).

## Entry, record and generation

An entry is what bilbo keeps of one file, page or note, as a sequence of records, numbered from 1 for each generation. A Markdown file's records are its lines, and those of a session or a conversation are its complete lines. A file whose earlier text changed gets a new generation, and the older one stays readable. [Outcomes](reference/commands.md#outcomes) says when a file gets one.

## Kind

A kind says which files bilbo claims and how they split into records. The kinds are `markdown`, `session`, `conversation` and `note`. A conversation is a chat or an email thread that another program exported in [bilbo's format](reference/conversation-files.md), and bilbo marks its text as other people's words. `bilbo recall <query> --kind note` prints the notes alone. [Detection](reference/commands.md#detection) says how bilbo picks a kind.

## Follow

A follow is a folder or a file bilbo keeps up with, and the kind that runs there. `bilbo refresh` keeps the follows, and the timer that setup installs runs it. While the config file declares no `follow`, bilbo keeps the default follows: the sessions folders of Claude Code, Codex and AGY. [Choose what bilbo keeps](guides/keeping.md) says how to follow a folder.

## Label and ref

An entry is found again by its capture label, `file:<path>` for a file. A ref is what `bilbo read` takes: an id, its last 10 characters as a hit prints it, or a session's own id, with or without a locator such as `#r3-7`. A note kept with no file has the capture label `note:<id>`. [The ref](reference/commands.md#the-ref) says how `bilbo read` takes one.

## Index

The catalog and the search index live in the cache folder and "hold nothing the store does not". A run that keeps something also brings the index up to date in the same run. `bilbo reindex` makes both again. See [The index](reference/commands.md#the-index).

## Note

Three things carry the word. A note can be a Markdown file in the notes folder, which the `note` skill writes and you can edit. It can be a note with no file, kept with `bilbo remember -`. And it can be a note a model wrote about an entry. `recall` prints the last two after the chunks. See [A note with no file](reference/commands.md#a-note-with-no-file).

## Tag

A tag is a label somebody declared for an entry: a person, an agent that passes it, or `bilbo derive` from a model's answer when you turn that on. See [Choose what bilbo keeps](guides/keeping.md#tag-what-you-keep). `--in tag:<name>` searches by it.

## Digest

The digest is the lists `bilbo digest` can print for a session's first prompt. A prompt hook runs it. [What your agent does with bilbo](guides/agents.md#the-first-prompt-of-a-session) says how it reaches the agent.

## Library

The library is a shelf of sources kept for citing. See [The library](guides/library.md).

## Plugin and timers

`bilbo setup` sees to the plugin in your tools and to two timers, one that runs `bilbo refresh` and one that runs `bilbo derive`. See [Set up bilbo](guides/setup.md).

## See also

- [Getting started](getting-started.md)
- [Commands](reference/commands.md)
