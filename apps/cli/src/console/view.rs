use std::ffi::OsString;

/// Not `CLAUDECODE`: it marks an IDE terminal a person types in.
pub const AGENT_MARKERS: [&str; 5] = [
    "AI_AGENT",
    "CLAUDE_CODE_CHILD_SESSION",
    "CODEX_THREAD_ID",
    "CODEX_CI",
    "ANTIGRAVITY_AGENT",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub terminal: bool,
    pub human: bool,
    pub paint: bool,
    pub unicode: bool,
    pub columns: usize,
    pub home: Option<&'static str>,
}

impl View {
    pub const PLAIN: View = View {
        terminal: false,
        human: false,
        paint: false,
        unicode: false,
        columns: 80,
        home: None,
    };

    pub const HUMAN: View = View {
        terminal: true,
        human: true,
        paint: true,
        unicode: true,
        columns: 80,
        home: None,
    };
}

pub fn home_of(var: &dyn Fn(&str) -> Option<OsString>) -> Option<&'static str> {
    let home = bilbo_settings::folder::home(var)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()?;
    (!home.trim_end_matches('/').is_empty()).then(|| &*Box::leak(home.into_boxed_str()))
}

pub fn decide(terminal: bool, macos: bool, var: impl Fn(&str) -> Option<OsString>) -> View {
    let set = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    let human = terminal && !AGENT_MARKERS.into_iter().any(set);
    let term_ok = var("TERM").is_some_and(|term| !term.is_empty() && term != "dumb");
    let colour = !set("NO_COLOR") && var("CLICOLOR").is_none_or(|v| v != "0") && term_ok;
    View {
        terminal,
        human,
        paint: human && colour,
        unicode: unicode(macos, var),
        columns: 80,
        home: None,
    }
}

pub fn unicode(macos: bool, var: impl Fn(&str) -> Option<OsString>) -> bool {
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|name| var(name).filter(|value| !value.is_empty()));
    macos
        || locale.is_some_and(|locale| {
            let locale = locale.to_string_lossy().to_ascii_lowercase();
            let codeset = locale.split('@').next().and_then(|l| l.rsplit_once('.'));
            codeset.is_some_and(|(_, codeset)| matches!(codeset, "utf-8" | "utf8"))
        })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{decide, home_of, unicode};

    const XTERM: (&str, &str) = ("TERM", "xterm-256color");

    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    fn view(terminal: bool, env: &[(&str, &str)]) -> (bool, bool) {
        let view = decide(terminal, true, vars(env));
        (view.human, view.paint)
    }

    #[test]
    fn the_human_view_needs_a_terminal_and_no_agent_marker() {
        assert_eq!(view(true, &[XTERM]), (true, true));
        assert_eq!(view(false, &[XTERM]), (false, false));
        for marker in [
            "AI_AGENT",
            "CLAUDE_CODE_CHILD_SESSION",
            "CODEX_THREAD_ID",
            "CODEX_CI",
            "ANTIGRAVITY_AGENT",
        ] {
            assert_eq!(
                view(true, &[XTERM, (marker, "1")]),
                (false, false),
                "{marker}"
            );
            assert_eq!(
                view(true, &[XTERM, (marker, "")]),
                (true, true),
                "empty {marker}"
            );
        }
        assert_eq!(view(true, &[XTERM, ("CLAUDECODE", "1")]), (true, true));
    }

    #[test]
    fn a_terminal_is_known_as_one_also_when_an_agent_gets_the_plain_view() {
        let agent = decide(true, true, vars(&[XTERM, ("AI_AGENT", "1")]));
        assert_eq!(
            (agent.terminal, agent.human, agent.paint),
            (true, false, false)
        );
        let pipe = decide(false, true, vars(&[XTERM]));
        assert_eq!((pipe.terminal, pipe.human), (false, false));
        assert!(decide(true, true, vars(&[XTERM])).terminal);
    }

    #[test]
    fn escapes_need_no_color_unset_clicolor_not_0_and_a_term() {
        assert_eq!(view(true, &[XTERM, ("NO_COLOR", "1")]), (true, false));
        assert_eq!(view(true, &[XTERM, ("NO_COLOR", "")]), (true, true));
        assert_eq!(view(true, &[XTERM, ("CLICOLOR", "0")]), (true, false));
        assert_eq!(view(true, &[XTERM, ("CLICOLOR", "1")]), (true, true));
        assert_eq!(view(true, &[("TERM", "dumb")]), (true, false));
        assert_eq!(view(true, &[("TERM", "")]), (true, false));
        assert_eq!(view(true, &[]), (true, false));
    }

    #[test]
    fn forced_colour_never_turns_the_plain_view_human() {
        let forced = [XTERM, ("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "1")];
        assert_eq!(view(false, &forced), (false, false));
        let agent = [
            XTERM,
            ("CLICOLOR_FORCE", "1"),
            ("FORCE_COLOR", "1"),
            ("AI_AGENT", "x"),
        ];
        assert_eq!(view(true, &agent), (false, false));
    }

    struct Locale {
        macos: bool,
        env: &'static [(&'static str, &'static str)],
        unicode: bool,
    }

    #[test]
    fn a_home_the_settings_refuse_shortens_nothing() {
        let with = |home: &'static str| {
            home_of(&move |name: &str| (name == "HOME").then(|| OsString::from(home)))
        };
        assert_eq!(with("/home/me/../other"), None);
        assert_eq!(with("/"), None);
        assert_eq!(with("/home/me"), Some("/home/me"));
        assert_eq!(home_of(&|_| None), None);
        assert_eq!(with("home/me"), None);
    }

    #[test]
    fn marks_are_unicode_on_macos_or_in_a_utf8_locale() {
        let cases = [
            Locale {
                macos: false,
                env: &[("LANG", "en_US.UTF-8")],
                unicode: true,
            },
            Locale {
                macos: false,
                env: &[("LANG", "C.utf8")],
                unicode: true,
            },
            Locale {
                macos: false,
                env: &[("LANG", "de_DE.UTF-8@euro")],
                unicode: true,
            },
            Locale {
                macos: false,
                env: &[("LANG", "C")],
                unicode: false,
            },
            Locale {
                macos: false,
                env: &[("LANG", "en_US.ISO-8859-1")],
                unicode: false,
            },
            Locale {
                macos: false,
                env: &[],
                unicode: false,
            },
            Locale {
                macos: false,
                env: &[("LC_ALL", "C"), ("LANG", "en_US.UTF-8")],
                unicode: false,
            },
            Locale {
                macos: false,
                env: &[("LC_CTYPE", "en_US.UTF-8"), ("LANG", "C")],
                unicode: true,
            },
            Locale {
                macos: false,
                env: &[("LC_ALL", ""), ("LANG", "en_US.UTF-8")],
                unicode: true,
            },
            Locale {
                macos: true,
                env: &[("LANG", "C")],
                unicode: true,
            },
            Locale {
                macos: true,
                env: &[],
                unicode: true,
            },
        ];
        for case in cases {
            let shown = unicode(case.macos, vars(case.env));
            assert_eq!(shown, case.unicode, "macos {} {:?}", case.macos, case.env);
        }
    }
}
