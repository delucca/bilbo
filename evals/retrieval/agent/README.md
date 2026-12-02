# Agent comparison

Check whether the eval’s fixed rules for opening search hits approximate what a real coding
agent reads. This runs both the rule and an agent on the same questions, judges their
retrieved context the same way, and compares the scores.

Supported arms are `ai-memory`, `claude-mem`, and `auto-memory`.
The default sample is the 20 IDs in [questions.txt](questions.txt).

## Run

Use the [eval prerequisites](../reference.md#prerequisites) and export
`CLAUDE_CODE_OAUTH_TOKEN` from a Claude subscription’s `claude setup-token` output.
From the repository root:

```sh
evals/retrieval/agent/run.sh ai-memory
```

`--questions id,id,...` selects questions; `--jobs N` sets the judge calls at once.
`BILBO_EVAL_AGENT_MODEL` overrides the default `claude-sonnet-5-5`.

The agent runs inside the arm’s container with its memory tools and no project code.
A hook limits reading to approximately 4,000 tokens; retrieved text is then packed and
judged under the main eval’s exact 4,000-token budget.

## Outputs

Runs resume from `~/.cache/bilbo-evals/retrieval/eval/agent-<arm>-<storekey>-<agentkey>/`
(or the base set by `BILBO_EVALS_CACHE`). They retain the retrieved context, verdicts,
and a comparison with the fixed rule.

[drive.py](drive.py) runs the agent, [budget.py](budget.py) enforces the reading limit,
and [compare.py](compare.py) compares scores and reading behavior.
See the [setup](../reference.md#running-the-eval) in detail and
[what the check found](../reference.md#the-read-rules-against-a-real-agent).
