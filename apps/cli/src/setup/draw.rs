use super::folders::{self, Ghost};
use super::screen::{KeyState, Q, State, ask_of};
use super::texts;
use crate::console::frame::{self, Asking, Block};
use crate::console::message::line;
use crate::console::terminal::{Cursor, Frame};
use crate::console::theme::{Glyph, Mark, Style, paint};
use crate::console::view::View;

pub fn safe_block(view: &View, block: &Block) -> Block {
    let one = |text: &String| line(view, text);
    match block {
        Block::Title(text) => Block::Title(one(text)),
        Block::Text(lines) => Block::Text(lines.iter().map(one).collect()),
        Block::Warning { head, why } => Block::Warning {
            head: one(head),
            why: one(why),
        },
        Block::Failure { head, details } => Block::Failure {
            head: one(head),
            details: details.iter().map(one).collect(),
        },
        Block::Fold { question, answer } => Block::Fold {
            question: one(question),
            answer: one(answer),
        },
        Block::Plan { title, lines } => Block::Plan {
            title: one(title),
            lines: lines.iter().map(one).collect(),
        },
        Block::Saved(text) => Block::Saved(one(text)),
        Block::End(text) => Block::End(one(text)),
        Block::Stop { head, last } => Block::Stop {
            head: one(head),
            last: one(last),
        },
        Block::Shut(text) => Block::Shut(one(text)),
    }
}

fn marked(view: &View, text: String) -> String {
    if view.paint {
        text
    } else {
        format!("{text}  {}", Glyph::Marked.text(view.unicode))
    }
}

pub fn render(s: &State, view: &View) -> Frame {
    let history: Vec<Vec<String>> = s
        .hist
        .iter()
        .map(|block| safe_block(view, block).drawn(view, true))
        .collect();
    if s.ended || s.q == Q::Run {
        return Frame {
            history,
            ..Frame::default()
        };
    }
    let refused = s.err.is_some() || s.tool_err.is_some();
    let top: Vec<String> = s
        .pend
        .iter()
        .flat_map(|block| {
            let dim = refused && matches!(block, Block::Warning { .. });
            safe_block(view, block).drawn(view, dim)
        })
        .collect();
    let asking = if refused {
        Asking::Refused
    } else {
        Asking::Open
    };
    let bar = asking.bar(view);
    let mut lines = vec![format!("{}  {}", asking.lead(view), line(view, &ask_of(s)))];
    let mut cursor: Option<(usize, String)> = None;
    let mut mark: Option<usize> = None;
    let mut focus: Option<(usize, usize)> = None;
    let mut tail: Option<String> = None;
    let pairs: Vec<(&str, &str)>;
    match s.q {
        Q::Tools | Q::Folders => {
            let folders_q = s.q == Q::Folders;
            pairs = if folders_q {
                keys_of(s)
            } else {
                texts::KEYS_LIST.to_vec()
            };
            for (at, row) in s.rows.iter().enumerate() {
                let here = at == s.cur;
                let hint = match (&row.hint, here) {
                    (Some(hint), true) => format!(" ({hint})"),
                    _ => String::new(),
                };
                let label = line(view, &format!("{}{hint}", row.label));
                let mut text = frame::list_row(view, asking, row.on, &label, here);
                if here && !view.paint {
                    text = marked(view, text);
                }
                lines.push(text);
                if here {
                    mark = Some(lines.len() - 1);
                    focus = Some((lines.len() - 1, lines.len()));
                }
                if let Some((fail, refusal)) = &s.tool_err
                    && *fail == at
                {
                    lines.push(format!(
                        "{bar}    {}",
                        paint(
                            view,
                            Style::Mark(Mark::Warning),
                            &frame::cut(view, &line(view, &refusal.0), frame::WIDTH - 5)
                        )
                    ));
                    lines.push(format!(
                        "{bar}    {}",
                        paint(
                            view,
                            Style::Note,
                            &frame::cut(view, &line(view, &refusal.1), frame::WIDTH - 5)
                        )
                    ));
                    focus = Some((lines.len() - 3, lines.len()));
                }
            }
            if folders_q {
                let add = add_row(s, view, asking);
                let at = lines.len();
                lines.extend(add.lines);
                cursor = add.cursor.map(|(row, before)| (row + at, before));
                mark = add.mark.map(|row| row + at).or(mark);
                focus = add.focus.map(|(a, b)| (a + at, b + at)).or(focus);
            }
        }
        Q::Way => {
            pairs = texts::KEYS_CHOOSE.to_vec();
            for (at, account) in s.accounts().iter().enumerate() {
                let here = at == s.way;
                let mut text = frame::choice_row(view, asking, here, &line(view, &account.text));
                if here {
                    text = marked(view, text);
                    mark = Some(lines.len());
                    focus = Some((lines.len(), lines.len() + 1));
                }
                lines.push(text);
            }
        }
        Q::Notes | Q::Model | Q::Apply => {
            pairs = if s.q == Q::Apply {
                texts::KEYS_APPLY.to_vec()
            } else {
                texts::KEYS_YN.to_vec()
            };
            lines.push(frame::yes_no_row(
                view,
                asking,
                s.yes,
                (texts::YES, texts::NO),
            ));
            focus = Some((lines.len() - 1, lines.len()));
        }
        Q::Key => {
            pairs = match s.key_state {
                Some(KeyState::Own) => texts::KEYS_KEY_KEEP_COMMAND.to_vec(),
                Some(KeyState::Came) => texts::KEYS_KEY_KEEP.to_vec(),
                Some(KeyState::Unasked | KeyState::Sends) => texts::KEYS_KEY_KEEP_SETTINGS.to_vec(),
                _ => texts::KEYS_KEY.to_vec(),
            };
            let stars = frame::mask(view, s.typed.char_count());
            lines.push(format!("{bar}  {stars}"));
            cursor = Some((lines.len() - 1, format!("{bar}  {stars}")));
            focus = Some((lines.len() - 1, lines.len()));
            if let Some(refusal) = &s.err {
                tail = Some(paint(view, Style::Mark(Mark::Warning), &refusal.0));
            }
        }
        Q::Run => unreachable!(),
    }
    let last = tail.unwrap_or_else(|| texts::keys_line(view, &pairs));
    lines.push(format!("{}  {last}", asking.corner(view)));
    let offset = top.len();
    let open: Vec<String> = top.into_iter().chain(lines).collect();
    let focus = focus.map_or(0..0, |(a, b)| a + offset..b + offset);
    Frame {
        history,
        open,
        cursor: cursor.map(|(row, before)| Cursor {
            row: row + offset,
            before,
        }),
        marked: mark.map(|at| at + offset),
        focus,
    }
}

struct AddRow {
    lines: Vec<String>,
    cursor: Option<(usize, String)>,
    mark: Option<usize>,
    focus: Option<(usize, usize)>,
}

fn add_row(s: &State, view: &View, asking: Asking) -> AddRow {
    let bar = asking.bar(view);
    let mut out = AddRow {
        lines: Vec::new(),
        cursor: None,
        mark: None,
        focus: None,
    };
    if s.cur != s.rows.len() {
        out.lines.push(format!(
            "{bar}  {}",
            paint(view, Style::Note, texts::ADD_A_FOLDER)
        ));
        return out;
    }
    let ellipsis = Glyph::Ellipsis.text(view.unicode);
    let room = frame::ADD_ROW;
    let escaped = line(view, &s.text);
    let count = escaped.chars().count();
    let shown_text = if count <= room {
        escaped
    } else {
        let keep = room - ellipsis.chars().count();
        format!(
            "{ellipsis}{}",
            escaped.chars().skip(count - keep).collect::<String>()
        )
    };
    let hits = folders::state_hits(s);
    let shown = folders::shown_hits(&hits, s.now.most, s.err.is_some(), &s.text);
    let pick = (shown > 0).then(|| s.mark % shown);
    let ghost = if s.text.is_empty() {
        Ghost::Rest(texts::PLACEHOLDER.to_owned())
    } else {
        folders::completion(&s.now, &s.text, pick.map(|at| &hits[at]))
    };
    let left = frame::WIDTH.saturating_sub(5 + shown_text.chars().count());
    let ghost = match ghost {
        Ghost::None => String::new(),
        Ghost::Rest(rest) => paint(
            view,
            Style::Note,
            &frame::cut(view, &line(view, &rest), left),
        ),
        Ghost::Arrow(path) => paint(
            view,
            Style::Note,
            &frame::cut(
                view,
                &line(
                    view,
                    &format!(" {} {path}", Glyph::Arrow.text(view.unicode)),
                ),
                left,
            ),
        ),
    };
    let lead = if s.err.is_some() {
        paint(
            view,
            Style::Mark(Mark::Warning),
            Glyph::Warn.text(view.unicode),
        )
    } else {
        paint(view, Style::Command, "+")
    };
    let before = format!("{bar}  {lead} {shown_text}");
    out.lines.push(format!("{before}{ghost}"));
    out.cursor = Some((0, before));
    if let Some(refusal) = &s.err {
        for (at, text) in [&refusal.0, &refusal.1].into_iter().enumerate() {
            let style = if at == 0 {
                Style::Mark(Mark::Warning)
            } else {
                Style::Note
            };
            out.lines.push(format!(
                "{bar}    {}",
                paint(
                    view,
                    style,
                    &frame::cut(view, &line(view, text), frame::WIDTH - 5)
                )
            ));
        }
    } else {
        for (at, hit) in hits.iter().take(shown).enumerate() {
            let room = if view.paint {
                frame::ADD_ROW - 1
            } else {
                frame::ADD_ROW - 3 - Glyph::Marked.text(view.unicode).chars().count()
            };
            let name = frame::cut(view, &line(view, &format!("{}/", hit.name)), room);
            if Some(at) == pick {
                out.lines.push(marked(view, format!("{bar}      {name}")));
                out.mark = Some(out.lines.len() - 1);
            } else {
                out.lines
                    .push(format!("{bar}      {}", paint(view, Style::Note, &name)));
            }
        }
        let stopped = s
            .listings
            .get(&folders::folder_of(&s.now, &s.text).unwrap_or_default())
            .is_some_and(|listing| listing.stopped);
        let extra = hits.len() - shown;
        if stopped || (shown > 0 && extra > 0) {
            let text = if stopped {
                texts::MANY.replace('·', Glyph::Dot.text(view.unicode))
            } else {
                texts::more_matches(extra)
            };
            out.lines
                .push(format!("{bar}      {}", paint(view, Style::Note, &text)));
        }
    }
    out.focus = Some((0, out.lines.len()));
    out
}

pub fn keys_of(s: &State) -> Vec<(&'static str, &'static str)> {
    if s.q != Q::Folders {
        return Vec::new();
    }
    let hits = folders::state_hits(s);
    let many = folders::shown_hits(&hits, s.now.most, s.err.is_some(), &s.text);
    let here = s.cur == s.rows.len();
    if here && !s.text.is_empty() {
        if many > 1 {
            texts::KEYS_ADD_MATCH.to_vec()
        } else if many == 1 {
            texts::KEYS_ADD_ONE.to_vec()
        } else {
            texts::KEYS_ADD_TEXT.to_vec()
        }
    } else if here && s.rows.is_empty() {
        texts::KEYS_ADD_ALONE.to_vec()
    } else if here {
        texts::KEYS_ADD_ROW.to_vec()
    } else {
        texts::KEYS_LIST.to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::render;
    use crate::console::frame::{Block, fold_lines, plain};
    use crate::console::keys::Key;
    use crate::console::view::View;
    use crate::setup::folders::shown;
    use crate::setup::machine::{Flags, Machine, closed, history, plain_view, whole};
    use crate::setup::screen::{Input, step};

    const WALK: [&str; 14] = [
        "down", " ", "enter", "y", "down", " ", "down", "~/Fi", "tab", "enter", "enter", "y",
        "enter", "enter",
    ];

    fn world() -> Machine {
        Machine::new(Flags::default())
    }

    fn painted(s: &crate::setup::screen::State) -> crate::console::terminal::Frame {
        render(s, &View::HUMAN)
    }

    fn dim_whole(line: &str) -> bool {
        line.is_empty() || (line.starts_with("\u{1b}[2m") && line.matches("\u{1b}[").count() == 2)
    }

    #[test]
    fn the_open_block_is_in_colour_and_the_fold_is_dim() {
        let m = world();
        let f = painted(&m.go(&["enter"]));
        assert_eq!(
            f.open[0],
            "\u{1b}[34m●\u{1b}[39m  Your agents can search Markdown notes you already keep, such as an Obsidian"
        );
        assert_eq!(f.open[2], "\u{1b}[2m│\u{1b}[22m");
        assert_eq!(
            f.open[3],
            "\u{1b}[36m◆\u{1b}[39m  Search your own notes too?"
        );
        let last = f.history.last().expect("a fold");
        assert_eq!(
            last[0],
            "\u{1b}[2m◇  Which tools should bilbo work with?\u{1b}[22m"
        );
        assert_eq!(
            last[1],
            "\u{1b}[2m│  Claude Code, Codex, Antigravity\u{1b}[22m"
        );
    }

    #[test]
    fn an_answered_block_is_dim_in_whole() {
        let m = world();
        let f = painted(&m.go(&["enter", "n"]));
        let block: Vec<String> = f.history.iter().flatten().cloned().collect();
        for line in &block[6..] {
            assert!(dim_whole(line), "{line}");
        }
        assert!(block.contains(
            &"\u{1b}[2m●  Your agents can search Markdown notes you already keep, such as an Obsidian\u{1b}[22m"
                .to_owned()
        ));
    }

    #[test]
    fn the_title_keeps_its_tone() {
        let m = world();
        let f = painted(&m.go(&[]));
        assert_eq!(
            f.history[0],
            ["\u{1b}[2m┌\u{1b}[22m  bilbo setup", "\u{1b}[2m│\u{1b}[22m"]
        );
        assert_eq!(f.history.len(), 1);
    }

    #[test]
    fn the_warning_keeps_two_tones_while_open_and_goes_dim_after() {
        let m = world();
        let f = painted(&m.to_list(&[]));
        let warn = f
            .open
            .iter()
            .find(|l| l.contains("skipped"))
            .expect("the warning");
        assert_eq!(
            warn,
            "\u{1b}[33m▲\u{1b}[39m  \u{1b}[33mSetup skipped ~/Documents/vault.\u{1b}[39m"
        );
        let under = f
            .open
            .iter()
            .find(|l| l.contains("background access"))
            .expect("why");
        assert_eq!(
            under,
            "\u{1b}[2m│\u{1b}[22m  \u{1b}[2mmacOS can block background access to folders in ~/Documents.\u{1b}[22m"
        );
        let f = painted(&m.go(&["enter", "y", "enter"]));
        let dim = f
            .history
            .iter()
            .flatten()
            .find(|l| l.contains("skipped"))
            .expect("the dim warning");
        assert_eq!(
            dim,
            "\u{1b}[2m▲  Setup skipped ~/Documents/vault.\u{1b}[22m"
        );
    }

    #[test]
    fn the_warning_goes_dim_while_a_refusal_shows() {
        let m = world();
        let f = painted(&m.to_add(&["x", "enter"]));
        let warn = f
            .open
            .iter()
            .find(|l| l.contains("skipped"))
            .expect("the warning");
        assert_eq!(
            warn,
            "\u{1b}[2m▲  Setup skipped ~/Documents/vault.\u{1b}[22m"
        );
    }

    #[test]
    fn the_box_is_in_colour_while_apply_is_open_and_dim_after() {
        let m = world();
        let f = painted(&m.go(&WALK[..13]));
        let at = f
            .open
            .iter()
            .position(|l| plain(l).contains("Setup will"))
            .expect("the box");
        assert!(f.open[at].starts_with("\u{1b}[32m◇\u{1b}[39m  Setup will \u{1b}[2m─"));
        assert!(f.open[at + 2].contains("\u{1b}[2m│\u{1b}[22m  Add bilbo to"));
        let f = painted(&m.go(&WALK));
        let block = f
            .history
            .iter()
            .find(|b| plain(&b[0]).contains("Setup will"))
            .expect("the box in history");
        assert!(
            block
                .iter()
                .all(|l| l.is_empty() || l.starts_with("\u{1b}[2m"))
        );
    }

    #[test]
    fn saved_end_and_cancel_keep_their_tones() {
        let m = world();
        let mut s = m.go(&WALK);
        closed(&mut s, &["Claude Code".to_owned()]);
        let f = painted(&s);
        assert_eq!(
            f.history[f.history.len() - 2][0],
            "\u{1b}[32m◆\u{1b}[39m  Saved your settings in ~/.config/bilbo/config.toml"
        );
        let s = step(m.go(&["enter", "n"]), &m, Input::Key(Key::Esc)).0;
        let f = painted(&s);
        assert!(f.history.last().expect("stop")[0].starts_with("\u{1b}[31m■  "));
    }

    #[test]
    fn the_open_texts_move_to_the_history_when_answered() {
        let m = world();
        assert_eq!(m.go(&["enter"]).pend.len(), 1);
        let s = m.go(&["enter", "n"]);
        assert!(
            matches!(s.pend.as_slice(), [Block::Text(lines)] if lines[0].starts_with("An AI model can read"))
        );
    }

    #[test]
    fn the_box_is_as_wide_as_its_longest_line() {
        let m = world();
        let mut s = m.go(&["enter", "n", "n", "y"]);
        closed(&mut s, &[]);
        let rows = history(&s);
        let box_rows: Vec<&String> = rows
            .iter()
            .filter(|l| {
                (l.starts_with("◇  Setup will") || l.starts_with("│  ") || l.starts_with('├'))
                    && l.ends_with(['╮', '│', '╯'])
            })
            .collect();
        assert!(box_rows.len() > 5);
        let widths: std::collections::BTreeSet<usize> =
            box_rows.iter().map(|l| l.chars().count()).collect();
        assert_eq!(widths.len(), 1);
    }

    #[test]
    fn tones_of_the_open_block() {
        let m = world();
        let f = painted(&m.go(&[]));
        assert_eq!(
            f.open[0],
            "\u{1b}[36m◆\u{1b}[39m  Which tools should bilbo work with?"
        );
        assert_eq!(
            f.open[1],
            "\u{1b}[36m│\u{1b}[39m  \u{1b}[32m◼\u{1b}[39m Claude Code"
        );
        assert_eq!(
            f.open[2],
            "\u{1b}[36m│\u{1b}[39m  \u{1b}[32m◼\u{1b}[39m \u{1b}[2mCodex\u{1b}[22m"
        );
        assert!(
            f.open
                .last()
                .expect("last")
                .contains("\u{1b}[36mspace\u{1b}[39m \u{1b}[2mcheck or uncheck\u{1b}[22m")
        );
    }

    #[test]
    fn the_add_row_tones() {
        let m = world();
        let f = painted(&m.to_list(&[]));
        assert_eq!(
            f.open[f.open.len() - 2],
            "\u{1b}[36m│\u{1b}[39m  \u{1b}[2m+ Add a folder\u{1b}[22m"
        );
        let f = painted(&m.to_add(&[]));
        assert_eq!(
            f.open[f.open.len() - 2],
            "\u{1b}[36m│\u{1b}[39m  \u{1b}[36m+\u{1b}[39m \u{1b}[2mtype or paste a folder's path\u{1b}[22m"
        );
        let f = painted(&m.to_add(&["~/Fi"]));
        assert_eq!(
            f.open[f.open.len() - 4],
            "\u{1b}[36m│\u{1b}[39m  \u{1b}[36m+\u{1b}[39m ~/Fi\u{1b}[2meld Notes/\u{1b}[22m"
        );
        assert_eq!(
            f.open[f.open.len() - 3],
            "\u{1b}[36m│\u{1b}[39m      Field Notes/"
        );
        assert_eq!(
            f.open[f.open.len() - 2],
            "\u{1b}[36m│\u{1b}[39m      \u{1b}[2mField Trips/\u{1b}[22m"
        );
    }

    #[test]
    fn a_refused_path_tones() {
        let m = world();
        let f = painted(&m.to_add(&["x", "enter"]));
        let o = &f.open[3..];
        assert_eq!(
            o[0],
            "\u{1b}[33m▲\u{1b}[39m  Which folders should bilbo search?"
        );
        assert_eq!(o[3], "\u{1b}[33m│\u{1b}[39m  \u{1b}[33m▲\u{1b}[39m x");
        assert_eq!(
            o[4],
            "\u{1b}[33m│\u{1b}[39m    \u{1b}[33mStart the full path with / or ~/\u{1b}[39m"
        );
        assert_eq!(
            o[5],
            "\u{1b}[33m│\u{1b}[39m    \u{1b}[2mFor example, ~/Field Notes\u{1b}[22m"
        );
        assert!(
            f.open
                .last()
                .expect("last")
                .starts_with("\u{1b}[33m└\u{1b}[39m")
        );
    }

    #[test]
    fn the_cursor_stands_where_the_typed_text_ends() {
        let m = world();
        let f = render(&m.to_add(&["~/Fi"]), &plain_view());
        let cursor = f.cursor.expect("a cursor");
        assert_eq!(
            (cursor.row, cursor.before.chars().count()),
            (f.open.len() - 4, "│  + ~/Fi".chars().count())
        );
        let f = render(&m.to_add(&[]), &plain_view());
        let cursor = f.cursor.expect("a cursor");
        assert_eq!(
            (cursor.row, cursor.before.chars().count()),
            (f.open.len() - 2, 5)
        );
        assert!(render(&m.go(&[]), &plain_view()).cursor.is_none());
        let f = render(&m.to_key("down", &["a", "b"]), &plain_view());
        let cursor = f.cursor.expect("a cursor");
        assert_eq!(
            (cursor.row, cursor.before.chars().count()),
            (f.open.len() - 2, "│  ab".chars().count())
        );
    }

    #[test]
    fn a_plan_line_too_long_for_the_box_wraps_inside_it() {
        let m = world();
        let s = m.go(&["enter", "n", "y", "enter"]);
        let rows: Vec<String> = render(&s, &plain_view()).open;
        let at = rows
            .iter()
            .position(|l| {
                l.contains("Send text from your finished Claude Code, Codex and Antigravity")
            })
            .expect("the long line");
        assert!(rows[at].ends_with('│'));
        assert!(rows[at + 1].starts_with("│    "));
        assert!(rows.iter().all(|l| l.chars().count() <= 80));
        let widths: std::collections::BTreeSet<usize> = rows
            .iter()
            .filter(|l| {
                (l.starts_with("◇  Setup will") || l.starts_with("│  ") || l.starts_with('├'))
                    && l.ends_with(['╮', '│', '╯'])
            })
            .map(|l| l.chars().count())
            .collect();
        assert_eq!(widths.len(), 1);
    }

    #[test]
    fn the_box_is_never_wider_than_80_columns() {
        let block = Block::Plan {
            title: "Setup will".to_owned(),
            lines: vec!["x ".repeat(60)],
        };
        assert!(
            block
                .lines(&plain_view())
                .iter()
                .all(|l| plain(l).chars().count() <= 80)
        );
    }

    #[test]
    fn a_fold_too_long_breaks_after_the_last_comma_that_fits() {
        let paths = [
            "/Users/you/Developer/garden",
            "/Users/you/Field Notes",
            "/Users/you/Field Trips",
            "/Users/you/work/notes",
            "/Users/you/work/site",
            "/Users/you/Music",
            "/Users/you/Pictures",
        ];
        let home = std::path::Path::new("/Users/you");
        let answer: Vec<String> = paths
            .iter()
            .map(|p| shown(home, std::path::Path::new(p)))
            .collect();
        let answer = answer.join(", ");
        let rows = fold_lines(&answer);
        assert!(rows.len() > 1);
        assert!(rows[0].ends_with(','));
        assert!(rows.iter().all(|l| format!("│  {l}").chars().count() <= 80));
        assert_eq!(rows.join(" "), answer);
        let block = Block::Fold {
            question: "Q".to_owned(),
            answer: answer.clone(),
        }
        .lines(&plain_view());
        assert!(block[2].starts_with("│  "));
        assert_eq!(fold_lines("a"), ["a"]);
        assert!(fold_lines("").is_empty());
    }

    #[test]
    fn paths_are_shown_with_a_tilde() {
        let home = std::path::Path::new("/Users/you");
        assert_eq!(
            shown(home, std::path::Path::new("/Users/you/vault")),
            "~/vault"
        );
        assert_eq!(shown(home, std::path::Path::new("/Volumes")), "/Volumes");
        assert_eq!(
            shown(home, std::path::Path::new("/Users/youth/x")),
            "/Users/youth/x"
        );
    }

    #[test]
    fn no_line_reaches_81_columns_in_the_walk() {
        let m = world();
        for n in 0..=WALK.len() {
            let f = render(&m.go(&WALK[..n]), &plain_view());
            for line in f.history.iter().flatten().chain(f.open.iter()) {
                assert!(plain(line).chars().count() <= 80, "{line}");
            }
        }
        let mut s = m.go(&["enter", "n", "n", "y"]);
        closed(&mut s, &[]);
        for line in history(&s) {
            assert!(line.chars().count() <= 80);
        }
        let _ = whole(&s);
    }
}
