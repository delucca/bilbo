use crate::console::view::View;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Bold,
    Dim,
    Red,
    Green,
    Yellow,
    Blue,
    Cyan,
    Magenta,
}

impl Tone {
    fn codes(self) -> (&'static str, &'static str) {
        match self {
            Tone::Bold => ("\x1b[1m", "\x1b[22m"),
            Tone::Dim => ("\x1b[2m", "\x1b[22m"),
            Tone::Red => ("\x1b[31m", "\x1b[39m"),
            Tone::Green => ("\x1b[32m", "\x1b[39m"),
            Tone::Yellow => ("\x1b[33m", "\x1b[39m"),
            Tone::Blue => ("\x1b[34m", "\x1b[39m"),
            Tone::Cyan => ("\x1b[36m", "\x1b[39m"),
            Tone::Magenta => ("\x1b[35m", "\x1b[39m"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Error,
    Warning,
    Done,
    Same,
    Nothing,
    Info,
}

impl Mark {
    pub fn glyph(self, unicode: bool) -> &'static str {
        let (unicode_glyph, ascii) = match self {
            Self::Error => ("■", "x"),
            Self::Warning => ("▲", "!"),
            Self::Done => ("◆", "*"),
            Self::Same => ("◇", "o"),
            Self::Nothing => ("○", "-"),
            Self::Info => ("●", "i"),
        };
        if unicode { unicode_glyph } else { ascii }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Heading,
    Name,
    Command,
    Turn,
    On,
    Note,
    Slot,
    Attention,
    Spinner,
    Mark(Mark),
}

impl Style {
    fn tone(self) -> Tone {
        match self {
            Self::Heading | Self::Name => Tone::Bold,
            Self::Command | Self::Turn => Tone::Cyan,
            Self::On => Tone::Green,
            Self::Attention => Tone::Yellow,
            Self::Spinner => Tone::Magenta,
            Self::Note | Self::Slot | Self::Mark(Mark::Same | Mark::Nothing) => Tone::Dim,
            Self::Mark(Mark::Error) => Tone::Red,
            Self::Mark(Mark::Warning) => Tone::Yellow,
            Self::Mark(Mark::Done) => Tone::Green,
            Self::Mark(Mark::Info) => Tone::Blue,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Active,
    Saved,
    Done,
    Info,
    Chosen,
    NotChosen,
    Skipped,
    Warn,
    Error,
    Checked,
    Unchecked,
    Bar,
    Top,
    Bottom,
    Join,
    RightTop,
    RightBottom,
    Rule,
    Ellipsis,
    Arrow,
    Dot,
    UpDown,
    LeftRight,
    Marked,
}

impl Glyph {
    pub fn text(self, unicode: bool) -> &'static str {
        let (glyph, ascii) = match self {
            Glyph::Active => ("◈", "?"),
            Glyph::Saved => return Mark::Done.glyph(unicode),
            Glyph::Done => ("◇", "o"),
            Glyph::Info => return Mark::Info.glyph(unicode),
            Glyph::Chosen => ("◉", "(*)"),
            Glyph::NotChosen => ("○", "( )"),
            Glyph::Skipped => ("○", "-"),
            Glyph::Warn => return Mark::Warning.glyph(unicode),
            Glyph::Error => return Mark::Error.glyph(unicode),
            Glyph::Checked => ("◼", "[x]"),
            Glyph::Unchecked => ("◻", "[ ]"),
            Glyph::Bar => ("│", "|"),
            Glyph::Top | Glyph::Bottom | Glyph::Join | Glyph::RightTop | Glyph::RightBottom => {
                return if unicode {
                    match self {
                        Glyph::Top => "┌",
                        Glyph::Bottom => "└",
                        Glyph::Join => "├",
                        Glyph::RightTop => "╮",
                        _ => "╯",
                    }
                } else {
                    "+"
                };
            }
            Glyph::Rule => ("─", "-"),
            Glyph::Ellipsis => ("…", "..."),
            Glyph::Arrow => ("→", "->"),
            Glyph::Dot => ("·", "|"),
            Glyph::UpDown => ("↑↓", "up/down"),
            Glyph::LeftRight => ("←→", "left/right"),
            Glyph::Marked => ("‹", "<"),
        };
        if unicode { glyph } else { ascii }
    }
}

pub fn spinner_mark(turn: usize, unicode: bool) -> &'static str {
    let marks: [&str; 4] = if unicode {
        ["◒", "◐", "◓", "◑"]
    } else {
        ["|", "/", "-", "\\"]
    };
    marks[turn % 4]
}

pub const ESC: u8 = 0x1b;
pub const LINE_START: &str = "\r";
pub const ERASE_DOWN: &str = "\x1b[J";
pub const ERASE_LINE: &str = "\x1b[2K";
pub const SHOW_CURSOR: &str = "\x1b[?25h";
pub const HIDE_CURSOR: &str = "\x1b[?25l";
pub const WRAP_OFF: &str = "\x1b[?7l";
pub const WRAP_ON: &str = "\x1b[?7h";

pub fn up(rows: usize) -> String {
    if rows == 0 {
        String::new()
    } else {
        format!("\x1b[{rows}A")
    }
}

pub fn paint(view: &View, style: Style, text: &str) -> String {
    if !view.paint || text.is_empty() {
        return text.to_owned();
    }
    let (open, close) = style.tone().codes();
    format!("{open}{text}{close}")
}

#[cfg(test)]
mod tests {
    use crate::console::view::View;

    use super::{
        ERASE_DOWN, ERASE_LINE, ESC, Glyph, HIDE_CURSOR, LINE_START, Mark, SHOW_CURSOR, Style,
        Tone, WRAP_OFF, WRAP_ON, paint, spinner_mark, up,
    };

    #[test]
    fn a_style_paints_only_when_the_view_paints() {
        assert_eq!(
            paint(&View::HUMAN, Style::Heading, "Usage:"),
            "\x1b[1mUsage:\x1b[22m"
        );
        assert_eq!(
            paint(&View::HUMAN, Style::Mark(Mark::Error), "■"),
            "\x1b[31m■\x1b[39m"
        );
        assert_eq!(paint(&View::HUMAN, Style::Note, ""), "");
        assert_eq!(paint(&View::PLAIN, Style::Heading, "Usage:"), "Usage:");
        let unpainted = View {
            paint: false,
            ..View::HUMAN
        };
        assert_eq!(paint(&unpainted, Style::Command, "x"), "x");
    }

    #[test]
    fn the_open_question_and_the_done_mark_share_no_glyph() {
        let marks = [
            Mark::Error,
            Mark::Warning,
            Mark::Done,
            Mark::Same,
            Mark::Nothing,
            Mark::Info,
        ];
        for unicode in [true, false] {
            for mark in marks {
                assert_ne!(Glyph::Active.text(unicode), mark.glyph(unicode), "{mark:?}");
                assert_ne!(Glyph::Chosen.text(unicode), mark.glyph(unicode), "{mark:?}");
            }
        }
        assert_eq!(Glyph::Active.text(true), "◈");
        assert_eq!(Glyph::Active.text(false), "?");
        assert_eq!(Glyph::Chosen.text(true), "◉");
        assert_eq!(Glyph::Saved.text(true), Mark::Done.glyph(true));
    }

    #[test]
    fn each_style_has_its_tone() {
        for (style, open, close) in [
            (Style::Heading, "\x1b[1m", "\x1b[22m"),
            (Style::Name, "\x1b[1m", "\x1b[22m"),
            (Style::Command, "\x1b[36m", "\x1b[39m"),
            (Style::Turn, "\x1b[36m", "\x1b[39m"),
            (Style::On, "\x1b[32m", "\x1b[39m"),
            (Style::Attention, "\x1b[33m", "\x1b[39m"),
            (Style::Note, "\x1b[2m", "\x1b[22m"),
            (Style::Slot, "\x1b[2m", "\x1b[22m"),
            (Style::Mark(Mark::Error), "\x1b[31m", "\x1b[39m"),
            (Style::Mark(Mark::Warning), "\x1b[33m", "\x1b[39m"),
            (Style::Mark(Mark::Done), "\x1b[32m", "\x1b[39m"),
            (Style::Mark(Mark::Same), "\x1b[2m", "\x1b[22m"),
            (Style::Mark(Mark::Nothing), "\x1b[2m", "\x1b[22m"),
            (Style::Mark(Mark::Info), "\x1b[34m", "\x1b[39m"),
        ] {
            assert_eq!(
                paint(&View::HUMAN, style, "x"),
                format!("{open}x{close}"),
                "{style:?}"
            );
        }
    }

    #[test]
    fn each_move_is_the_bytes_a_terminal_takes() {
        assert_eq!(up(3), "\x1b[3A");
        assert_eq!(up(0), "");
        assert_eq!(LINE_START, "\r");
        assert_eq!(ERASE_DOWN, "\x1b[J");
        assert_eq!(ERASE_LINE, "\x1b[2K");
        assert_eq!(SHOW_CURSOR, "\x1b[?25h");
        assert_eq!(HIDE_CURSOR, "\x1b[?25l");
        assert_eq!(WRAP_OFF, "\x1b[?7l");
        assert_eq!(WRAP_ON, "\x1b[?7h");
        assert_eq!(ESC, 0x1b);
        assert_eq!(spinner_mark(5, true), "◐");
        assert_eq!(spinner_mark(7, false), "\\");
        assert_eq!(Glyph::UpDown.text(false), "up/down");
        assert_eq!(
            paint(&View::HUMAN, Style::Spinner, "◒"),
            "\x1b[35m◒\x1b[39m"
        );
    }

    #[test]
    fn every_tone_is_bold_dim_or_a_basic_colour() {
        for tone in [
            Tone::Bold,
            Tone::Dim,
            Tone::Red,
            Tone::Green,
            Tone::Yellow,
            Tone::Blue,
            Tone::Cyan,
            Tone::Magenta,
        ] {
            let (open, close) = tone.codes();
            for code in [open, close] {
                let param: u8 = code
                    .strip_prefix("\x1b[")
                    .and_then(|c| c.strip_suffix('m'))
                    .and_then(|c| c.parse().ok())
                    .unwrap();
                assert!(
                    matches!(param, 1 | 2 | 22 | 31..=36 | 39),
                    "{tone:?} {code:?}"
                );
            }
        }
    }
}
