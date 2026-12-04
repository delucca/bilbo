# The library

The library is the pages you keep as sources, so that your agent answers from them and cites them, and bilbo checks each citation. It is built from pages, tags and `bilbo cite`, and from a convention the plugin's skills keep.

## What a source is

A source is a page: the text of a web page, a saved file or a PDF that bilbo itself got, "converted and kept word for word" as one entry.

The entry's text opens with a frontmatter that holds, among other fields, its `id`, the day it was `fetched`, its `origin` and the `digest` of its body.

By the skills' convention a source carries the tag `library` and the tag of its corpus, and each corpus has a guide, `guide-<corpus>.md` in the notes folder, with a paragraph a source.

The same origin kept again is the same entry.

## Add a source through your agent

Say "remember this page" and give the URL, or a saved file and the URL it came from.

The skill is written to look at the page first, and a look does not keep it. It is written to read the capture, to choose the lines that are the document's own text, and to keep them with the tags `library` and the corpus's. It is then written to read back what bilbo kept, to write the source's paragraph in the corpus's guide and to keep the guide with the same two tags.

The skill is written to have bilbo fetch or read the page, and to leave the source's text as bilbo kept it.

## Add a source by hand

Three steps keep a page by hand. A corpus also needs a guide, `guide-<corpus>.md` in the notes folder with a paragraph for the source, kept with the tags `library` and the corpus's as the sources are: the `remember` skill is written to do both, and the `reference` skill is written to take a tag with no guide for no corpus. The examples use a saved page, so that no page is fetched.

First, look: `bilbo remember <file> --origin <url> --look`, or `bilbo remember <url> --look`. A look does not keep the page. It holds the converted text and prints four facts, with its warnings on stderr.

```console
$ bilbo remember /home/me/raised-beds.html --origin https://example.org/garden/beds --look
bilbo: navigation suspect: lines 1-5, 5 lines of links only
capture: /home/me/.local/state/bilbo/.looks/d06b100594e4a0f40c41e1c3b3339714-c4c574389790707caad974b59194adc9.capture
read as: html
title: Raised beds
lines: 8-17 of 19
```

`capture:` is the path of the file that holds the converted text, `read as:` how bilbo read the page, `title:` the title a keep would give, or `-` when the page has no title line, in which case a keep uses the origin, and `lines:` the lines a keep is advised to take. A warning names a menu, a lost heading and the like, as `navigation suspect` does here.

Second, keep the lines you choose, with the path after `capture:` as the target: `bilbo remember <capture> --lines <ranges> --tag library --tag <corpus>`.

```console
$ bilbo remember /home/me/.local/state/bilbo/.looks/d06b100594e4a0f40c41e1c3b3339714-c4c574389790707caad974b59194adc9.capture --lines 8-17 --tag library --tag gardening
bilbo: kept https://example.org/garden/beds as 01M918CG81NKSS76BE8RHZPDNZ
bilbo: tagged 1 entry
bilbo: tag:gardening is new
bilbo: tag:library is new
new 1, appended 0, new generation 0, unchanged 0, refused 0
records 20, raw bytes 482, stored bytes 666
```

The run says on stderr that the page was kept, and `tag:<name> is new` for a tag no entry carried before.

Third, read what was kept: `bilbo read <id>` prints the entry's outline, and its first outline line is the frontmatter's. `bilbo read <id>#r1-<k>` prints those records.

```console
$ bilbo read 01M918CG81NKSS76BE8RHZPDNZ
bilbo:01M918CG81NKSS76BE8RHZPDNZ
kind: markdown
label: url:https://example.org/garden/beds (capture)
label: tag:gardening
label: tag:library
captured: 2026-12-04 19:27 UTC
records: 20
generation: 1
outline:
#r1-8 frontmatter
#r9-13 Raised beds
#r14-17 Raised beds > Size
#r18-20 Raised beds > Soil
end: #r1-20 of 20 records
```

```console
$ bilbo read 01M918CG81NKSS76BE8RHZPDNZ#r1-8
#r1-8 ---
id: 01M918CG81NKSS76BE8RHZPDNZ
fetched: 2026-12-04
origin: "url: https://example.org/garden/beds"
digest: sha256:d5023b9b762ca1d31a2abc63543a4428ed1997981ccc993b7e48afce4ad7a43e
kept: 8-17
capture: external
---
end: #r1-8 of 20 records
```

With no `--look`, a run given a URL, or a saved file with `--origin`, keeps the whole page, and `--lines` goes with a capture a look printed and keeps the lines you name. A PDF is read by the program `pages.pdf.program` names, `pdftotext` by default, and `--columns` "leaves `-layout` out, which is the program's own reading order". A page bilbo fails to fetch is one you save and keep with `--origin`. A look is old after 24 hours by default, and then bilbo refuses its capture.

[A look](../reference/commands.md#a-look) and [The lines of a capture](../reference/commands.md#the-lines-of-a-capture) have the rest.

## Ask the library

Ask "what do the docs say about X", and the `reference` skill runs. It is written to list the tags and read a corpus's guide, to pick the sources that answer, and to read what it picked, by section when a source is long.

It is then written to search for what the picks leave open, to cite each claim it takes from a source, and to check the citations before it answers.

By hand, `bilbo recall --in tag:<corpus> <words>` searches the entries that carry a corpus's tag.

## Citations

A citation is `bilbo:<ref> "<quote>"`, with the ref an entry id or its last 10 characters, with or without a locator.

`bilbo cite <file>` checks each citation of a draft against what bilbo keeps. It prints one row a citation, and a last line that counts them.

A `bilbo:` ref with no quote after it gets no row: it is not checked, and stderr says so, with `no quote after bilbo:<entry>; it was not checked`, in a run that can still exit 0.

This draft holds three citations:

```console
$ cat /home/me/draft.md
The carrot rows were thinned in March.
bilbo:01JC5Q3V7XKM4P8R2T6W9YB0DG#r13-17 "142 seedlings were left in four rows"
The same fact, cited by a short id.
The short id points at other lines.
bilbo:2T6W9YB0DG#r9-12 "142 seedlings were left in four rows"
The beans are in the south bed.
The fence is old.
bilbo:2T6W9YB0DG "The beans were sown along the south fence"
```

A row is the line the citation is on, the verdict, the ref as the draft has it, and the detail:

```console
$ bilbo cite /home/me/draft.md
2	ok	01JC5Q3V7XKM4P8R2T6W9YB0DG#r13-17	#r14
5	elsewhere	2T6W9YB0DG#r9-12	the quote is in #r14
8	not found	2T6W9YB0DG	nearest: #r10 The north bed holds the carrots. The south
checked 3, ok 1, elsewhere 1, failed 1
```

"`ok` and `elsewhere` pass and the other eight fail."

`ok` says the quote is in the cited records, by the rule of [The text a quote is matched against](../reference/commands.md#the-text-a-quote-is-matched-against): both are folded before they are compared, and three dots in a quote stand for text left out. `elsewhere` passes too: it says the quote is in the entry but not whole inside the cited records, and its detail gives the locator to cite in its place.

So a passing check alone does not show that a citation points at the right records. The second row of the example passes as `elsewhere`: the quote is in `#r14`, and the draft cited `#r9-12`. Read the verdict, not only the exit code, which is 0 when every citation is `ok` or `elsewhere`.

A verdict says where a quote stands. It does not say whether the quote supports the claim above it, which is why the `reference` skill is written to read each quote against its claim.

The table of verdicts says what to do for each, in [The verdicts](../reference/commands.md#the-verdicts). A quote needs 6 words unless `cite.least_words` is set.

## Keep the library out of the lists

To keep the sources out of the lists at a session's first prompt, set `digest.not_in`, and `recall` finds them as before. The command below writes the list whole, so values the key already holds are replaced and what they kept out can come back into the lists. `bilbo config digest.not_in` prints the list to add to.

```sh
bilbo config set digest.not_in '["tag:library"]'
```

## See also

- [What your agent does with bilbo](agents.md)

- [Tag what you keep](keeping.md#tag-what-you-keep)

- [`bilbo cite`](../reference/commands.md#cite)
