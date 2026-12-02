# Retrieval results

Saved scores from the retrieval eval. Each JSON file is a copy of the score file its run
wrote: one file per arm, and one per row for bilbo, whose eight
[rows](../reference.md#bilbos-rows) are `bilbo*.json`. `variation/` holds nine arms’ scores
on the [query variations](../reference.md#query-variation).

The [scoreboard](../reference.md#scoreboard) sets the rows side by side, with the day and
the judge of each. Earlier runs are in its [history](../reference.md#history).

## Read the scores

- **Headline (`query`)**: the weighted mean of class scores. Each question scores the
  fraction of its reference facts found in retrieved context.
- **`prompt`**: retrieval using the developer’s message instead of the agent’s search query.
  claude-mem’s is its session-start text, not a search.
- **Misled**: on `query`, an older value was retrieved without the current fact that replaces it.
- **Gold and random controls**: evidence lines and random lines from the same project,
  packed to 4,000 tokens and judged the same way.

Runs use 143 answerable questions and a 4,000-token context budget. bilbo also has four rows
at [its own answer size](../reference.md#bilbo-at-its-own-answer-size). The scores measure
retrieval, not generated answers, and no-answer questions are not scored yet.

## Comparison limits

The corpus is selected, with later projects screened for operational procedures. Tools use
different ingestion paths and models, and some return more results than their defaults.
The rows were judged on four days, in two [judge setups](../reference.md#the-judge).
Query variations preserve project vocabulary, so they test framing rather than independence
from the wording of the source sessions.

Read the [caveats](../reference.md#caveats) of each arm with its numbers.
To reproduce a run, follow the [eval instructions](../README.md#run-a-small-eval); bilbo’s
rows have [their own commands](../reference.md#bilbos-rows).
