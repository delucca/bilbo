# Set up bilbo

This page shows what `bilbo setup` does and how to run it, at a terminal or with nobody there. It also says how to change an answer and how to undo it.

## What setup does

`bilbo setup` makes a machine ready for bilbo. Run it again at any time, and after every new bilbo: a step that is as it should be is `kept`.

It has seven steps, in this order:

- `notes`: the notes folder your agents write in, there and followed as Markdown.
- `claude`: the plugin in Claude Code.
- `codex`: the plugin in Codex.
- `codex-hooks`: Codex's trust of the plugin's hooks.
- `agy`: the plugin in Antigravity.
- `refresh-timer`: a timer that runs `bilbo refresh` every `setup.refresh.every`, 10 minutes by default.
- `derive-timer`: a timer that runs `bilbo derive` every `setup.derive.every`, 30 minutes by default. Its runs send nothing while AI notes are off.

A tool whose program setup does not find under its default name is `skipped`, as is a tool you switched off. On a Linux with no `systemctl`, or whose user manager is offline, the two timers are `skipped`.

Each tool is changed through its own commands and never by writing its files.

## Answer the questions

Run by a person at a terminal, setup shows screens, each only when it is due. A plain run shows a screen only while what it would set is undecided.

This is an example from bilbo's tests: Claude Code and Antigravity are checked, and Codex is not.

```text
┌  bilbo setup
│
◇  Which tools should bilbo work with?
│  Claude Code, Antigravity
│
●  Your agents can search Markdown notes you already keep, such as an Obsidian
│  vault. bilbo reads the folders you choose and never writes there.
│
◇  Search your own notes too?
│  Yes
│
▲  Setup skipped ~/Documents/vault.
│  macOS can block background access to folders in ~/Documents.
│
◇  Which folders should bilbo search?
│  ~/vault, ~/Field Notes
│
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
│
●  bilbo will use claude-sonnet-5-5.
│
◇  Setup will ────────────────────────────────────────────────────────────────╮
│                                                                             │
│  Add bilbo to Claude Code and Antigravity                                   │
│  Keep a copy of your Claude Code and Antigravity sessions on this machine   │
│  Search your notes in ~/vault and ~/Field Notes, and never change them      │
│  Save the notes your agents write in ~/.local/share/bilbo/notes             │
│  Send text from your finished Claude Code and Antigravity sessions to       │
│    Anthropic for AI notes                                                   │
│  Use claude-sonnet-5-5 with your Claude Code login                          │
│  Check every 10 minutes for new sessions and changes in your notes folders  │
│  Check every 30 minutes for finished Claude Code and Antigravity sessions   │
│    that still need notes                                                    │
│                                                                             │
├─────────────────────────────────────────────────────────────────────────────╯
│
◇  Apply these changes?
│  Yes
│
◆  Saved your settings in ~/.config/bilbo/config.toml
│
└  Done. Start a new session in Claude Code and Antigravity to use bilbo.
```

The box `Setup will` lists what setup will do. Setup saves and installs nothing until you answer Yes at `Apply these changes?`.

Ctrl-C cancels. Esc cancels too, except while you are typing a folder path, when it clears the path. A cancel leaves everything as it was and exits 1.

A Yes to the model's question can send text to a provider: "A Yes to the model that you apply and that turns sending on lets bilbo send text from all the finished sessions it keeps to the provider you choose for AI notes, those of a tool you uncheck later and those kept by hand among them." [AI notes](ai-notes.md) says what is sent.

[The screens](../reference/commands.md#the-screens) lists the keys and says when each screen shows.

## Choose the folders to search

A Yes to `Search your own notes too?` lists the folders setup finds: the vaults Obsidian lists, which are offered whatever `setup.suggest` holds, then the folders of that key, `~/notes` and `~/Notes` by default, when they are there.

On a plain run each folder is checked. Under `--ask`, a folder found that you do not follow yet is unchecked. The last row adds a folder you type, and Tab completes the path.

Each checked folder is followed as Markdown. Adding a folder only makes it a Markdown follow.

Under `--ask`, unchecking a folder takes out its `markdown` follow, and a No to `Search your own notes too?` takes out those of every folder of yours, so those follows no longer keep what the folders gain.

The folder your agents write in is another one, `setup.notes`: the folder `--notes`, a variable or the config file names, else its default, bilbo's own notes folder.

On macOS a folder in a place a timer's run cannot read is not listed, and setup says so. To follow a folder later, see [Choose what bilbo keeps](keeping.md#follow-a-folder).

## Give it an API key

Setup asks for a key only after a Yes to the model's question and the choice of an API key's account. [AI notes](ai-notes.md) says what that Yes means.

Setup keeps the key in the macOS keychain through `security`, in your login keyring through `secret-tool` on Linux, and where it does not find that program, in a file only you can read in the state folder.

The config file holds no key: setup writes the command that prints it. [The API key](../reference/commands.md#the-api-key) has the rest.

## Run it with nobody at the terminal

Setup shows its screens only when standard input and standard error are the same terminal, `TERM` is set and is neither empty nor `dumb`, and no agent runs bilbo. Anywhere else, from a script, a pipe or an agent, it asks nothing and runs from the config file, the variables, the flags and the defaults.

Five flags help there: `--claude`, `--codex` and `--agy` name a tool's program, `--notes` names the notes folder and `--plugin` names the folder that holds the plugin.

It prints seven rows, the fields apart by tabs. This is an example from bilbo's tests of the rows of a first run on a machine with the three tools:

```text
notes	installed	made /home/me/.local/share/bilbo/notes and followed it in /home/me/.config/bilbo/config.toml, after the default follows it would replace
claude	installed	bilbo@bilbo from /home/me/.local/state/bilbo/plugin/claude/6c296ac01b6fcd16
codex	installed	bilbo@bilbo from /home/me/.local/state/bilbo/plugin/codex/6c296ac01b6fcd16
codex-hooks	installed	Codex trusts 2 hooks of bilbo@bilbo
agy	installed	bilbo from /home/me/.local/state/bilbo/plugin/agy/6c296ac01b6fcd16
refresh-timer	installed	every 10m, log /home/me/.local/state/bilbo/timer/refresh.log
derive-timer	installed	every 30m, log /home/me/.local/state/bilbo/timer/derive.log; derive.enabled is false in the config and the unit
```

The second field is `installed`, `updated`, `kept`, `skipped` or `failed`. Setup exits 1 when a step or a row failed.

## Read the report

After the screens, a person reads a sentence a step and a tally. This is an example from bilbo's tests of what the report looks like in a run where only Claude Code was found and an API key was given:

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

When a step failed, the tally says how many and what to run. No step stops the next, but `codex-hooks`, which runs only when the `codex` step ended `installed`, `updated` or `kept`.

A step that fails part way puts nothing back. The next `bilbo setup` looks and goes on from what it finds.

## Change an answer later

`bilbo setup --ask` shows each screen that applies, starting from what is set now. Under `--ask`, a Yes to the model that you leave as it was adds `session` to `derive.all` when the save carries the model's answers, and unchecking a tool there does not stop the sessions bilbo already keeps of it from being sent. To change one key, run `bilbo config set <key> <value>`.

## The timers

On macOS setup writes a launchd agent for each timer. On Linux it writes a systemd user timer for each.

A unit runs this bilbo by its own path and carries the folders setup saw and a `PATH`. It carries no other variable: set every other key in the config file.

Each run appends what it prints to `refresh.log` or `derive.log` in the folder `setup.timer.logs` names, by default the folder `timer` of the state folder.

A unit file that differs from what setup would write is written again, "whoever changed it: put lines of your own in a systemd drop-in, which setup never reads."

The intervals are `setup.refresh.every` and `setup.derive.every`, and the next `bilbo setup` writes a changed one into the unit. [The timers](../reference/commands.md#the-timers) says what a unit holds.

## Remove it

`bilbo setup --remove` takes out the plugin, the timers and the API key setup keeps, by name. [Remove bilbo](../install.md#remove-bilbo) shows its rows.

## See also

- [Install](../install.md)
- [AI notes](ai-notes.md)
- [What your agent does with bilbo](agents.md)
- [Troubleshooting](../troubleshooting.md)
