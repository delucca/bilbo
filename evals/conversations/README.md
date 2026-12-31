# Conversations eval

How often does `bilbo recall` bring back the right chat or email for a question asked by someone who only half remembers it? This eval keeps a small invented corpus of conversations, asks 40 questions and counts where the answer turns up. It needs `python3` and a bilbo binary, and no key, model or network.

```sh
python3 evals/conversations/measure.py <path to bilbo>
python3 evals/conversations/measure.py --self-test
```

The first command measures. It works in a scratch folder with its own home, store, state, cache and config, which it removes at the end, so your bilbo store is never read or written. It exits 0 whatever the numbers are: there is no threshold, and only a broken run fails, such as a file bilbo refuses or conversations that differ with and without `--kind conversation`.

The second command checks the script with a stand-in for bilbo, checks that every corpus file keeps the conversation format and that every question names a file and messages that exist. It needs no bilbo.

## What it counts

Each question is asked with `recall.conversations_budget` at 1000 (the default), 2500 and 4000 tokens.

| Number | A question counts when |
|---|---|
| Right conversation found | some result is from the file that holds the answer |
| Right message inside a result | every message that holds the answer is printed whole by those results, so one that a cut result breaks off does not count |
| Right conversation first | the first result is from that file |

The script prints the numbers for all questions, for each language, and for chats and email threads apart, then lists every miss. It also prints how many of the corpus's messages each budget can hold at once. A budget that holds a good part of the corpus finds some answers by luck, so the share of right conversations in first place says more than the share found.

## The corpus and the questions

`corpus/` holds 16 conversations and 357 messages, half in Brazilian Portuguese and half in English: group chats, Slack channels and email threads, mostly short, with typos, slang and answers that make no sense without their question. Topics overlap on purpose: several buildings and trips, and lifts, keys, boilers and deposits that come up in more than one conversation, because a corpus where each topic appears once measures nothing. Every person, place and number is invented.

`questions.jsonl` holds 20 questions in each language, worded loosely and in other words than the messages use, a few with a typo. Each names the file and the message ids that answer it.

The questions were written before the first run. Do not change them, or the corpus, after seeing the numbers: the numbers would then mean nothing. A question found to be wrong (its ids do not answer it) is the exception, and the change is written down here.

A corpus that one author invents is easier than real chat: it is small, its topics are tidy and each question has one clear answer. Read the numbers as a way to compare two versions of bilbo, and not as how well it will do on your own messages.

## Results

bilbo 1.2.0, 2026-12-31: 16 conversations, 357 messages, 40 questions

| Budget | Messages of the corpus it holds |
|---:|---:|
| 1000 | 24/355 (7%) |
| 2500 | 62/355 (17%) |
| 4000 | 104/355 (29%) |

| Questions | Budget | Right conversation found | Right message inside a result | Right conversation first |
|---|---:|---:|---:|---:|
| all (40) | 1000 | 32/40 (80%) | 28/40 (70%) | 20/40 (50%) |
| all (40) | 2500 | 37/40 (92%) | 35/40 (88%) | 20/40 (50%) |
| all (40) | 4000 | 39/40 (98%) | 36/40 (90%) | 20/40 (50%) |
| Portuguese (20) | 1000 | 15/20 (75%) | 12/20 (60%) | 11/20 (55%) |
| Portuguese (20) | 2500 | 18/20 (90%) | 17/20 (85%) | 11/20 (55%) |
| Portuguese (20) | 4000 | 20/20 (100%) | 18/20 (90%) | 11/20 (55%) |
| English (20) | 1000 | 17/20 (85%) | 16/20 (80%) | 9/20 (45%) |
| English (20) | 2500 | 19/20 (95%) | 18/20 (90%) | 9/20 (45%) |
| English (20) | 4000 | 19/20 (95%) | 18/20 (90%) | 9/20 (45%) |
| chat (30) | 1000 | 23/30 (77%) | 20/30 (67%) | 12/30 (40%) |
| chat (30) | 2500 | 27/30 (90%) | 25/30 (83%) | 12/30 (40%) |
| chat (30) | 4000 | 29/30 (97%) | 26/30 (87%) | 12/30 (40%) |
| email (10) | 1000 | 9/10 (90%) | 8/10 (80%) | 8/10 (80%) |
| email (10) | 2500 | 10/10 (100%) | 10/10 (100%) | 8/10 (80%) |
| email (10) | 4000 | 10/10 (100%) | 10/10 (100%) | 8/10 (80%) |

At the default budget of 1000 tokens, `recall` shows the right conversation for 32 of the 40 questions, and at 2500 for 37. It puts it first for 20 at every budget. The corpus is small, so a budget of 2500 shows about a sixth of it and finds some answers by luck: the 20 say more than the 37. `recall` matches words, and these questions were written on purpose in others than the messages use. Why each miss happens was not looked into.

The default is the smaller one because the room comes on top of the 6,500 tokens of the other two lists, and a long answer is cut by the harness that asked for it.
