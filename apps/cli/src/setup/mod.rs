pub mod answers;
pub mod ask;
pub mod notes;
pub mod question;
pub mod view;

use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use bilbo_derive::keys::{ENABLED, IN};
use bilbo_entries::follows::Follow;
use bilbo_llm::keys::PROVIDER;
use bilbo_settings::error::Error;
use bilbo_settings::file::File;
use bilbo_settings::folder;
use bilbo_settings::key::{Flag, Key, Origin, Resolved, Source};
use bilbo_setup::keys::Section;
use bilbo_setup::plugin::Agent;
use bilbo_setup::report::Status;
use bilbo_setup::steps::{self, Ports, Request, Taking, Timing, Tool, Way};
use bilbo_setup::suggest::{self, Listed, Suggestion};
use bilbo_setup::timer::Scheduler;
use bilbo_store::entries::StoreError;
use bilbo_store::layout::Layout;
use bilbo_store::segments::Store;
use clap::Command;
use clap::builder::NonEmptyStringValueParser;

use self::answers::{Saved, Stopped};
use self::ask::{AiNow, Asked, Looks, NotesNow, Now, Offered, Probe, SessionNow, ToolNow};
use self::question::Count;
use crate::console::args::usage;
use crate::console::env::{Env, Var, Who};
use crate::console::message::{Message, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::{
    self, FOLLOW, FOLLOW_TOOLS, Group, KindKey, SETUP_AGY_ENABLED, SETUP_AGY_PROGRAM,
    SETUP_CLAUDE_ENABLED, SETUP_CLAUDE_PROGRAM, SETUP_CODEX_ENABLED, SETUP_CODEX_PROGRAM,
    SETUP_NOTES, SETUP_PLUGIN, SETUP_TIMER_LOGS, Settings, folder_variables,
};

const SUMMARY: &str = "Install the plugin and the timers on this machine";
const ABOUT: &str =
    "bilbo setup: install the plugin in Claude Code, Codex and AGY, and the timers.";
const USAGE: &str = "bilbo setup [--ask] [--claude <program>] [--codex <program>]
              [--agy <program>] [--notes <folder>] [--plugin <folder>]
  bilbo setup --remove [--claude <program>] [--codex <program>]
              [--agy <program>]";

#[derive(Debug, clap::Args)]
#[command(about = SUMMARY, before_help = ABOUT, override_usage = USAGE, after_help = PAGE)]
pub struct Args {
    #[arg(
        long,
        value_name = "program",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Claude Code's program, over setup.claude.program"
    )]
    pub claude: Option<String>,
    #[arg(
        long,
        value_name = "program",
        value_parser = NonEmptyStringValueParser::new(),
        help = "Codex's program, over setup.codex.program"
    )]
    pub codex: Option<String>,
    #[arg(
        long,
        value_name = "program",
        value_parser = NonEmptyStringValueParser::new(),
        help = "AGY's program, over setup.agy.program"
    )]
    pub agy: Option<String>,
    #[arg(
        long,
        value_name = "folder",
        value_parser = NonEmptyStringValueParser::new(),
        help = "The notes folder to make and follow, over setup.notes"
    )]
    pub notes: Option<String>,
    #[arg(
        long,
        value_name = "folder",
        value_parser = NonEmptyStringValueParser::new(),
        help = "The folder that holds the plugin, over setup.plugin"
    )]
    pub plugin: Option<String>,
    #[arg(long, help = "Ask every question again, what is set as the default")]
    pub ask: bool,
    #[arg(long, help = "Take the plugin and the timers out; the notes stay")]
    pub remove: bool,
}

const PAGE: &str = "\
Output:
  <step> <status> <detail>   a line a step, its fields apart by tabs
  <status>  installed, updated, kept, removed, absent, skipped or failed

Exit:
  0  no step failed
  1  a step failed or an answer could not be read; the line says why
  2  usage or config error, or a store root that is bilbo 0.20's

Examples:
  bilbo setup --claude ~/.local/bin/claude

Docs: https://github.com/delucca/bilbo/wiki/Commands#setup";

pub struct Schedule<'a> {
    pub units: &'a dyn Fn() -> Result<PathBuf, Error>,
    pub program: &'static str,
    pub missing: Status,
}

pub type Agents = dyn Fn(&'static str, PathBuf, Option<&Path>, &Section) -> Box<dyn Agent>;

pub type Vars<'a> = answers::Vars<'a>;
pub type Offers<'a> = dyn Fn(&Settings, &Vars<'_>) -> Result<Offered, Failure> + 'a;
pub type Named = Option<(&'static str, &'static str)>;
pub type Vias<'a> = dyn Fn(&Settings, &Vars<'_>) -> Result<Named, Failure> + 'a;

pub struct Hand<'a> {
    pub kind: &'a str,
    pub sessions: &'a str,
    pub shell: &'a str,
    pub save: &'a dyn Fn(&Settings, &Path) -> notes::Answer,
    pub table: &'a dyn Fn(&Follow) -> String,
    pub count: &'a dyn Fn(&Path, &str) -> Count,
    pub apps: &'a dyn Fn(&Vars<'_>) -> Vec<Box<dyn Listed>>,
    pub kept_out: &'a dyn Fn(Option<&Path>, &Path) -> Option<PathBuf>,
    pub offers: &'a Offers<'a>,
    pub vias: &'a Vias<'a>,
    pub schedule: Option<Schedule<'a>>,
    pub kinds: &'a [&'static KindKey],
    pub providers: &'a [&'static Group],
    pub agent: &'a Agents,
    pub scheduler: &'a dyn Fn(PathBuf, PathBuf, &Section) -> Box<dyn Scheduler>,
    pub check: &'a dyn Fn(&Layout) -> Result<(), StoreError>,
    pub read: &'a dyn Fn(&Path) -> std::io::Result<Vec<u8>>,
    pub find: &'a dyn Fn(&OsStr, &OsStr) -> Option<PathBuf>,
}

fn flagged<T>(
    resolved: &Resolved<T>,
    key: &Key<T>,
    source: &Source<'_>,
    name: &'static str,
    text: Option<&String>,
) -> Result<Resolved<T>, Failure>
where
    T: Clone,
{
    let flag = text
        .map(|text| Flag::parse(key, source, name, text))
        .transpose()?;
    Ok(resolved.clone().with_flag(flag))
}

fn inside(
    layout: &Layout,
    folder: &Path,
    sentence: impl Fn(&Path, &Path) -> String,
) -> Result<(), Failure> {
    if Store::is_inside_root(layout, folder).map_err(unlooked)? {
        return Err(Failure::Config(sanitize(&sentence(folder, &layout.root))));
    }
    Ok(())
}

fn unlooked(error: StoreError) -> Failure {
    match Failure::from(error) {
        Failure::Refused(text) | Failure::Output(text) => Failure::Config(text),
        other => other,
    }
}

fn canonical_or_given(path: PathBuf) -> PathBuf {
    fs::canonicalize(&path).unwrap_or(path)
}

fn clause(settings: &Settings) -> Option<String> {
    let said = if !settings.derive.enabled.value {
        format!("{} is false", bilbo_derive::keys::ENABLED.about.name)
    } else if settings.llm.provider.value.is_empty() {
        format!("{} is empty", bilbo_llm::keys::PROVIDER.about.name)
    } else if settings.derive.named.value.is_empty() {
        format!("{} is empty", bilbo_derive::keys::IN.about.name)
    } else {
        return None;
    };
    Some(format!("{said} in the config and the unit"))
}

type Programs<'a> = [&'a Resolved<PathBuf>; 3];

fn found_of(path: &OsString, programs: Programs<'_>, hand: &Hand<'_>) -> [Option<PathBuf>; 3] {
    programs.map(|program| (hand.find)(program.value.as_os_str(), path))
}

fn tools_of(
    found: [Option<PathBuf>; 3],
    settings: &Settings,
    programs: Programs<'_>,
    hand: &Hand<'_>,
    codex_home: Option<&Path>,
    timer: &Section,
) -> [Tool; 3] {
    let [claude, codex, agy] = programs;
    let [found_claude, found_codex, found_agy] = found;
    [
        (
            "claude",
            None,
            settings.setup.claude_enabled.value,
            claude,
            (
                SETUP_CLAUDE_ENABLED.about.name,
                SETUP_CLAUDE_PROGRAM.about.name,
            ),
            found_claude,
        ),
        (
            "codex",
            Some("codex-hooks"),
            settings.setup.codex_enabled.value,
            codex,
            (
                SETUP_CODEX_ENABLED.about.name,
                SETUP_CODEX_PROGRAM.about.name,
            ),
            found_codex,
        ),
        (
            "agy",
            None,
            settings.setup.agy_enabled.value,
            agy,
            (SETUP_AGY_ENABLED.about.name, SETUP_AGY_PROGRAM.about.name),
            found_agy,
        ),
    ]
    .map(
        |(step, hooks, enabled, program, (switch, program_key), found)| {
            let way = if enabled {
                let value = program.value.to_string_lossy().into_owned();
                match found {
                    Some(found) => Way::Found {
                        folder: found.parent().map(Path::to_path_buf).unwrap_or_default(),
                        agent: (hand.agent)(step, found, codex_home, timer),
                    },
                    None => Way::Missing {
                        value,
                        default: matches!(program.origin, Origin::Default),
                    },
                }
            } else {
                Way::Off
            };
            Tool {
                step,
                switch,
                program_key,
                hooks,
                way,
            }
        },
    )
}

fn taken_out(
    settings: &Settings,
    path: &OsString,
    hand: &Hand<'_>,
    programs: Programs<'_>,
    found: [Option<PathBuf>; 3],
) -> Outcome {
    let tools = tools_of(found, settings, programs, hand, None, &settings.setup_timer);
    let scheduler = match &hand.schedule {
        None => Timing::Absent,
        Some(schedule) => match (schedule.units)() {
            Err(error) => Timing::Refused(sanitize(&error.to_string())),
            Ok(units) => match (hand.find)(OsStr::new(schedule.program), path) {
                Some(found) => Timing::Has((hand.scheduler)(found, units, &settings.setup_timer)),
                None => Timing::Missing {
                    program: schedule.program,
                    status: schedule.missing,
                },
            },
        },
    };
    let report = steps::remove(&Taking { tools, scheduler });
    let failed = view::failed(&report, true);
    let rows = report.clone();
    let mut outcome = Outcome::new(view::rows(&report, &crate::console::view::View::PLAIN))
        .with_human(move |view| view::rows(&rows, view))
        .on_every_terminal();
    if let Some(message) = failed {
        outcome = outcome
            .with_diagnostics(vec![message])
            .with_exit(Exit::Refused);
    }
    outcome
}

pub fn removal_alone(root: &Command, args: &Args) -> Result<(), Failure> {
    if !args.remove {
        return Ok(());
    }
    for (given, flag, reason) in [
        (&args.notes, "--notes", "a removal leaves the notes folder"),
        (&args.plugin, "--plugin", "a removal reads no plugin folder"),
    ] {
        if given.is_some() {
            return Err(usage(
                root,
                format!("{flag} does not stand with --remove: {reason}"),
                Some("setup"),
            ));
        }
    }
    Ok(())
}

pub fn ask_alone(root: &Command, args: &Args, env: &Env) -> Result<(), Failure> {
    if !args.ask {
        return Ok(());
    }
    let reason = if args.remove {
        "--ask does not stand with --remove: a removal asks nothing"
    } else if matches!(env.who, Who::Nobody) {
        "--ask needs a person at a terminal; bilbo config set <key> <value> changes an answer anywhere"
    } else {
        return Ok(());
    };
    Err(usage(root, reason.to_owned(), Some("setup")))
}

struct Checked {
    decision: notes::Decision,
    logs: PathBuf,
    units: Option<PathBuf>,
    codex_home: Option<PathBuf>,
}

fn preflight(
    settings: &Settings,
    env: &Env,
    hand: &Hand<'_>,
    notes: &Resolved<Option<PathBuf>>,
    config_folder: bool,
) -> Result<Checked, Failure> {
    let layout = settings.layout();
    (hand.check)(&layout).map_err(unlooked)?;
    let decision = notes::decide(
        notes,
        &settings.follow.value,
        hand.kind,
        &settings.config.value,
    );
    if !matches!(decision.plan, notes::Plan::Skip | notes::Plan::Failed(_)) {
        let followed = decision.followed;
        inside(&layout, &decision.folder, |folder, root| {
            if followed {
                format!(
                    "the followed notes folder {} is inside the store root {}, which holds only segments; follow a notes folder outside the root",
                    folder.display(),
                    root.display()
                )
            } else {
                format!(
                    "{key} names {}, inside the store root {}, which holds only segments; set {key} to a folder outside the root",
                    folder.display(),
                    root.display(),
                    key = SETUP_NOTES.about.name
                )
            }
        })?;
    }
    if (config_folder || decision.plan == notes::Plan::Save)
        && let Some(folder) = settings.config.value.parent()
    {
        inside(&layout, folder, |folder, root| {
            format!(
                "the config file's folder {} is inside the store root {}, which holds only segments; set {key} to a folder outside it",
                folder.display(),
                root.display(),
                key = settings::ROOT.about.name
            )
        })?;
    }
    let logs = settings
        .setup
        .timer_logs
        .value
        .clone()
        .unwrap_or_else(|| settings.state.value.join("timer"));
    if hand.schedule.is_some() {
        inside(&layout, &logs, |folder, root| {
            format!(
                "{key} names {}, inside the store root {}, which holds only segments; set {key} to a folder outside the root",
                folder.display(),
                root.display(),
                key = SETUP_TIMER_LOGS.about.name
            )
        })?;
    }
    let units = match &hand.schedule {
        Some(schedule) => {
            let units = (schedule.units)()?;
            inside(&layout, &units, |folder, root| {
                format!(
                    "the units' folder {} is inside the store root {}, which holds only segments; set {key} to a folder outside it",
                    folder.display(),
                    root.display(),
                    key = settings::ROOT.about.name
                )
            })?;
            Some(units)
        }
        None => None,
    };
    let codex_home = if settings.setup.codex_enabled.value {
        Some(folder::home(&*env.var)?)
    } else {
        None
    };
    Ok(Checked {
        decision,
        logs,
        units,
        codex_home,
    })
}

fn programs_of(
    args: &Args,
    settings: &Settings,
    source: &Source<'_>,
) -> Result<[Resolved<PathBuf>; 3], Failure> {
    Ok([
        flagged(
            &settings.setup.claude_program,
            &SETUP_CLAUDE_PROGRAM,
            source,
            "--claude",
            args.claude.as_ref(),
        )?,
        flagged(
            &settings.setup.codex_program,
            &SETUP_CODEX_PROGRAM,
            source,
            "--codex",
            args.codex.as_ref(),
        )?,
        flagged(
            &settings.setup.agy_program,
            &SETUP_AGY_PROGRAM,
            source,
            "--agy",
            args.agy.as_ref(),
        )?,
    ])
}

type Flagged = (Resolved<Option<PathBuf>>, Resolved<Option<PathBuf>>);

fn extras(args: &Args, settings: &Settings, source: &Source<'_>) -> Result<Flagged, Failure> {
    let plugin = flagged(
        &settings.setup.plugin,
        &SETUP_PLUGIN,
        source,
        "--plugin",
        args.plugin.as_ref(),
    )?;
    let notes = flagged(
        &settings.setup.notes,
        &SETUP_NOTES,
        source,
        "--notes",
        args.notes.as_ref(),
    )?;
    Ok((plugin, notes))
}

fn carried_variables(env: &Env) -> Vec<(String, OsString)> {
    folder_variables()
        .into_iter()
        .filter_map(|name| {
            (env.var)(name)
                .filter(|value| !value.is_empty())
                .map(|value| (name.to_owned(), value))
        })
        .collect()
}

fn carrying(carried: &[(String, OsString)]) -> impl Fn(&str) -> Option<OsString> + '_ {
    move |name| {
        carried
            .iter()
            .find(|(carried, _)| carried == name)
            .map(|(_, value)| value.clone())
    }
}

struct Gone<'a> {
    settings: &'a Settings,
    programs: Programs<'a>,
    plugin: &'a Resolved<Option<PathBuf>>,
    checked: Checked,
    found: [Option<PathBuf>; 3],
    path: &'a OsString,
    unit: Option<Settings>,
}

fn finish(env: &Env, hand: &Hand<'_>, gone: Gone<'_>) -> Result<Outcome, Failure> {
    let Gone {
        settings,
        programs,
        plugin,
        checked,
        found,
        path,
        unit,
    } = gone;
    let Checked {
        decision,
        logs,
        units,
        codex_home,
    } = checked;
    let own = env
        .program
        .as_ref()
        .and_then(|program| fs::canonicalize(program).ok());
    let package = match &plugin.value {
        Some(folder) => Some(canonical_or_given(folder.clone())),
        None => own
            .as_deref()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .map(|prefix| canonical_or_given(prefix.join("share/bilbo"))),
    };

    let section = settings.setup_timer.clone();
    let tools = tools_of(
        found,
        settings,
        programs,
        hand,
        codex_home.as_deref(),
        &section,
    );

    let scheduler = match &hand.schedule {
        None => Timing::Absent,
        Some(schedule) => match (hand.find)(OsStr::new(schedule.program), path) {
            Some(found) => Timing::Has((hand.scheduler)(
                found,
                units.clone().unwrap_or_default(),
                &section,
            )),
            None => Timing::Missing {
                program: schedule.program,
                status: schedule.missing,
            },
        },
    };

    let carried = carried_variables(env);
    let unit_var = carrying(&carried);
    let unit = match unit {
        Some(unit) => unit,
        None => settings::load(&unit_var, hand.read, hand.kinds, hand.providers)?,
    };

    let request = Request {
        plugin: package,
        plugin_key: SETUP_PLUGIN.about.name,
        program: own,
        logs,
        variables: carried.clone(),
        clause: clause(&unit),
        section,
    };
    let said = Rc::new(RefCell::new(Vec::new()));
    let saver = |folder: &Path| (hand.save)(settings, folder);
    let keeper = notes::Keeper {
        decision,
        kind: hand.kind,
        config: settings.config.value.clone(),
        save: &saver,
        said: Rc::clone(&said),
    };
    let ports = Ports {
        notes: Box::new(keeper),
        tools,
        scheduler,
    };
    let report = steps::run(&request, &ports);
    let failed = view::failed(&report, false);
    let rows = report.clone();
    let mut outcome = Outcome::new(view::rows(&report, &crate::console::view::View::PLAIN))
        .with_human(move |view| view::rows(&rows, view))
        .on_every_terminal();
    let mut diagnostics = said.borrow().clone();
    diagnostics.extend(failed.iter().cloned());
    if !diagnostics.is_empty() {
        outcome = outcome.with_diagnostics(diagnostics);
    }
    if failed.is_some() {
        outcome = outcome.with_exit(Exit::Refused);
    }
    Ok(outcome)
}

pub fn run(
    _root: &Command,
    args: &Args,
    env: &mut Env,
    settings: &Settings,
    hand: &Hand<'_>,
) -> Result<Outcome, Failure> {
    let programs = {
        let none = File::default();
        let source = Source {
            var: &*env.var,
            file: &none,
        };
        programs_of(args, settings, &source)?
    };
    let path = (env.var)("PATH").unwrap_or_default();
    if args.remove {
        let found = found_of(&path, programs.each_ref(), hand);
        return Ok(taken_out(settings, &path, hand, programs.each_ref(), found));
    }
    if matches!(env.who, Who::Person) {
        return asking(args, env, settings, hand, &path);
    }
    let none = File::default();
    let source = Source {
        var: &*env.var,
        file: &none,
    };
    let (plugin, notes) = extras(args, settings, &source)?;
    let checked = preflight(settings, env, hand, &notes, false)?;
    let found = found_of(&path, programs.each_ref(), hand);
    finish(
        env,
        hand,
        Gone {
            settings,
            programs: programs.each_ref(),
            plugin: &plugin,
            checked,
            found,
            path: &path,
            unit: None,
        },
    )
}

struct Loaded {
    settings: Settings,
    unit: Settings,
    programs: [Resolved<PathBuf>; 3],
    plugin: Resolved<Option<PathBuf>>,
    notes: Resolved<Option<PathBuf>>,
    checked: Checked,
}

fn loaded(
    args: &Args,
    env: &Env,
    hand: &Hand<'_>,
    bytes: &[u8],
    config: &Path,
    unit_var: &Vars<'_>,
) -> Result<Loaded, Failure> {
    let (settings, unit) = answers::views(
        bytes,
        config,
        &*env.var,
        unit_var,
        hand.kinds,
        hand.providers,
    )?;
    let none = File::default();
    let source = Source {
        var: &*env.var,
        file: &none,
    };
    let programs = programs_of(args, &settings, &source)?;
    let (plugin, notes) = extras(args, &settings, &source)?;
    let checked = preflight(&settings, env, hand, &notes, false)?;
    Ok(Loaded {
        settings,
        unit,
        programs,
        plugin,
        notes,
        checked,
    })
}

fn read_config(hand: &Hand<'_>, config: &Path) -> Result<answers::Read, Failure> {
    match (hand.read)(config) {
        Ok(bytes) => Ok(answers::Read {
            present: true,
            bytes,
        }),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(answers::Read {
                present: false,
                bytes: Vec::new(),
            })
        }
        Err(error) => Err(Failure::from(Error::Read {
            path: config.to_path_buf(),
            reason: error.to_string(),
        })),
    }
}

fn variable_of(origin: &Origin, key: &'static str) -> Option<(&'static str, &'static str)> {
    match origin {
        Origin::Variable(name) => Some((*name, key)),
        _ => None,
    }
}

fn gathered(
    args: &Args,
    first: &Loaded,
    hand: &Hand<'_>,
    env: &Env,
    found: &[Option<PathBuf>; 3],
    offered: Offered,
) -> Result<Now, Failure> {
    let (settings, unit) = (&first.settings, &first.unit);
    let none = File::default();
    let source = Source {
        var: &*env.var,
        file: &none,
    };
    let sessions = FOLLOW
        .resolve(&source)?
        .value
        .into_iter()
        .filter(|follow| follow.kind.as_deref() == Some(hand.sessions))
        .zip(FOLLOW_TOOLS)
        .map(|(follow, word)| SessionNow {
            word,
            path: follow.path,
        })
        .collect();
    let apart = |name: &str| {
        if Some(name) == SETUP_NOTES.about.variable {
            None
        } else {
            (env.var)(name)
        }
    };
    let own = SETUP_NOTES
        .resolve(&Source {
            var: &apart,
            file: &none,
        })?
        .value
        .unwrap_or_default();
    let tool = |word: &'static str,
                switch: &'static Key<bool>,
                found: &Option<PathBuf>,
                on: &Resolved<bool>| ToolNow {
        word,
        switch,
        found: found.is_some(),
        enabled: on.value,
        origin: on.origin.clone(),
    };
    let vias = (hand.vias)(settings, &*env.var)?;
    let variable = variable_of(&settings.derive.enabled.origin, ENABLED.about.name)
        .or_else(|| variable_of(&settings.llm.provider.origin, PROVIDER.about.name))
        .or(vias);
    let provider = unit.llm.provider.value.clone();
    let decision = &first.checked.decision;
    Ok(Now {
        ask: args.ask,
        root: settings.root.value.clone(),
        shell: hand.shell.to_owned(),
        session: hand.sessions.to_owned(),
        markdown: hand.kind.to_owned(),
        tools: [
            tool(
                "claude",
                &SETUP_CLAUDE_ENABLED,
                &found[0],
                &settings.setup.claude_enabled,
            ),
            tool(
                "codex",
                &SETUP_CODEX_ENABLED,
                &found[1],
                &settings.setup.codex_enabled,
            ),
            tool(
                "agy",
                &SETUP_AGY_ENABLED,
                &found[2],
                &settings.setup.agy_enabled,
            ),
        ],
        follow: settings.follow.origin.clone(),
        sessions,
        list: settings.follow.value.clone(),
        own,
        notes: NotesNow {
            key: SETUP_NOTES.about.name,
            origin: first.notes.origin.clone(),
            variable: matches!(settings.setup.notes.origin, Origin::Variable(_)),
            held: match settings.setup.notes.origin {
                Origin::File { .. } => settings.setup.notes.value.clone(),
                _ => None,
            },
            destination: (decision.plan != notes::Plan::Skip).then(|| decision.folder.clone()),
        },
        ai: AiNow {
            undecided: matches!(settings.derive.enabled.origin, Origin::Default),
            variable,
            enabled_key: ENABLED.about.name,
            enabled: unit.derive.enabled.value,
            provider_key: PROVIDER.about.name,
            provider,
            names_key: IN.about.name,
            names: unit.derive.named.value.clone(),
            names_set: !matches!(unit.derive.named.origin, Origin::Default),
            offers: offered.offers,
            way: offered.way,
        },
    })
}

struct Disk<'a> {
    hand: &'a Hand<'a>,
    settings: &'a Settings,
    var: Var,
    config: &'a Path,
}

impl Looks for Disk<'_> {
    fn count(&self, folder: &Path, kind: &str) -> Count {
        (self.hand.count)(folder, kind)
    }

    fn suggestions(&self, taken: &[PathBuf]) -> Vec<Suggestion> {
        let apps = (self.hand.apps)(&*self.var);
        let listed: Vec<&dyn Listed> = apps.iter().map(|app| &**app).collect();
        let usual: Vec<PathBuf> = self
            .settings
            .setup
            .suggest
            .value
            .iter()
            .filter_map(|text| folder::typed(text, &*self.var).ok())
            .collect();
        suggest::folders(&listed, &usual, taken, &|path| match self.probe(path) {
            Ok(Probe::Folder { canonical }) => Some(canonical),
            _ => None,
        })
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        notes::canonical_of(path)
    }

    fn probe(&self, path: &Path) -> Result<Probe, Failure> {
        Ok(match notes::looked_at(path) {
            Ok(Some(true)) => match fs::canonicalize(path) {
                Ok(canonical) => Probe::Folder { canonical },
                Err(error) => Probe::Unreadable(error.to_string()),
            },
            Ok(_) => Probe::Not,
            Err(error) => Probe::Unreadable(error.to_string()),
        })
    }

    fn inside(&self, path: &Path) -> Result<bool, Failure> {
        Store::is_inside_root(&self.settings.layout(), path).map_err(unlooked)
    }

    fn kept_out(&self, path: &Path) -> Option<PathBuf> {
        let home = folder::home(&*self.var)
            .ok()
            .and_then(|home| fs::canonicalize(home).ok());
        (self.hand.kept_out)(home.as_deref(), path)
    }

    fn refuses(&self, folder: &Path, list: &[Follow]) -> Option<String> {
        let asked = Resolved {
            value: Some(folder.to_path_buf()),
            origin: Origin::File {
                path: PathBuf::new(),
                line: 0,
            },
        };
        match notes::decide(&asked, list, self.hand.kind, self.config).plan {
            notes::Plan::Failed(sentence) => Some(sentence),
            _ => None,
        }
    }
}

fn stopped(message: Message) -> Outcome {
    Outcome::new(String::new())
        .with_diagnostics(vec![message])
        .with_exit(Exit::Config)
}

fn asking(
    args: &Args,
    env: &mut Env,
    settings: &Settings,
    hand: &Hand<'_>,
    path: &OsString,
) -> Result<Outcome, Failure> {
    let config = settings.config.value.clone();
    let read = read_config(hand, &config)?;
    let carried = carried_variables(env);
    let unit_var = carrying(&carried);
    let first = loaded(args, env, hand, &read.bytes, &config, &unit_var)?;
    let found = found_of(path, first.programs.each_ref(), hand);
    let mut offered = (hand.offers)(&first.unit, &unit_var)?;
    for offer in &mut offered.offers {
        if let Some(tool) = &mut offer.tool {
            tool.found = (hand.find)(OsStr::new(&tool.program), path)
                .and_then(|found| found.into_os_string().into_string().ok());
        }
    }
    let now = gathered(args, &first, hand, env, &found, offered)?;
    let looks = Disk {
        hand,
        settings: &first.settings,
        var: env.var.clone(),
        config: &config,
    };
    let stdin = std::mem::replace(&mut env.stdin, Box::new(io::empty()));
    let mut input = BufReader::new(stdin);
    let answered = match ask::ask(env, &mut input, &now, &looks)? {
        Asked::Ended => {
            return Ok(Outcome::new(String::new()).with_diagnostics(vec![question::ended()]));
        }
        Asked::Done(answered) => *answered,
    };
    let mut current = first;
    if answered.asked {
        let saved = {
            let shown: &Env = env;
            let decide = |destination: Option<&Path>, decided: bool, list: &[Follow]| {
                let resolved = Resolved {
                    value: destination.map(Path::to_path_buf),
                    origin: if decided {
                        Origin::File {
                            path: PathBuf::new(),
                            line: 0,
                        }
                    } else {
                        Origin::Default
                    },
                };
                let decision = notes::decide(&resolved, list, hand.kind, &config);
                (decision.plan == notes::Plan::Save).then(|| notes::canonical_of(&decision.folder))
            };
            let verify = |seen: &Settings| -> Result<(), Failure> {
                let none = File::default();
                let source = Source {
                    var: &*shown.var,
                    file: &none,
                };
                let (_, notes) = extras(args, seen, &source)?;
                preflight(seen, shown, hand, &notes, true).map(|_| ())
            };
            answers::save(&answers::Request {
                now: &now,
                answers: &answered,
                config: &config,
                read: &read,
                table: hand.table,
                decide: &decide,
                verify: &verify,
                run: &*shown.var,
                unit: &unit_var,
                kinds: hand.kinds,
                groups: hand.providers,
            })
        };
        match saved {
            Ok(Saved::Nothing) => (env.notice)(&question::no_change()),
            Ok(Saved::Written {
                config: file,
                bytes,
                unsynced,
                followed,
            }) => {
                if let Some(folder) = &followed
                    && let Count::Files { files, .. } = (hand.count)(folder, hand.kind)
                    && files > 0
                {
                    (env.notice)(&question::notes_there(folder, files));
                }
                (env.notice)(&match &unsynced {
                    None => question::saved(&file),
                    Some(error) => question::saved_unsynced(&file, error),
                });
                current = loaded(args, env, hand, &bytes, &config, &unit_var)?;
            }
            Err(Stopped::Changed) => return Ok(stopped(question::changed())),
            Err(Stopped::Refused(refusal)) => return Ok(stopped(refusal.message())),
            Err(Stopped::Failed(failure)) => return Err(failure),
        }
    }
    let Loaded {
        settings,
        unit,
        programs,
        plugin,
        checked,
        ..
    } = current;
    finish(
        env,
        hand,
        Gone {
            settings: &settings,
            programs: programs.each_ref(),
            plugin: &plugin,
            checked,
            found,
            path,
            unit: Some(unit),
        },
    )
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use std::cell::RefCell;
    use std::ffi::OsStr;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use bilbo_setup::keys::Section;
    use bilbo_setup::plugin::Agent;
    use bilbo_setup::timer::Scheduler;

    use bilbo_store::entries::StoreError;
    use bilbo_store::layout::Layout;

    use bilbo_entries::follows::Follow;
    use bilbo_setup::suggest::Listed;

    use super::ask::{Offer, Offered, ToolWay};
    use super::question::Count;
    use super::{Hand, Vars, notes, run};
    use crate::console::args::{Parsed, parse, typed};
    use crate::console::env::{Env, Who};
    use crate::console::outcome::Failure;
    use crate::console::settings::{self, Settings};
    use crate::console::view::View;
    use crate::{Cli, bilbo, kind_keys, provider_keys};

    fn usage_error(words: &[&str]) -> Failure {
        let root = bilbo();
        let args: Vec<OsString> = ["bilbo", "setup"]
            .into_iter()
            .chain(words.iter().copied())
            .map(OsString::from)
            .collect();
        match parse(&root, &args) {
            Err(failure) => failure,
            Ok(Parsed::Matches(matches)) => typed::<Cli>(&root, &matches).expect_err("an error"),
            Ok(other) => panic!("{other:?}"),
        }
    }

    #[test]
    fn setup_takes_only_its_options() {
        for (words, reason) in [
            (&["x"][..], "unexpected argument 'x'"),
            (&["--all"], "unknown option '--all'"),
            (&["--claude"], "--claude needs a value"),
        ] {
            match usage_error(words) {
                Failure::Usage {
                    reason: found,
                    usage,
                    page,
                } => {
                    assert_eq!(found, reason, "{words:?}");
                    assert_eq!(
                        usage,
                        [
                            "usage: bilbo setup [--ask] [--claude <program>] [--codex <program>]",
                            "       [--agy <program>] [--notes <folder>] [--plugin <folder>]",
                            "       bilbo setup --remove [--claude <program>] [--codex <program>]",
                            "       [--agy <program>]"
                        ],
                        "{words:?}"
                    );
                    assert_eq!(page, "bilbo setup --help");
                }
                other => panic!("{words:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn removal_takes_only_what_goes_with_it() {
        let setup = |words: &[&str]| {
            let root = bilbo();
            let args: Vec<OsString> = ["bilbo", "setup"]
                .into_iter()
                .chain(words.iter().copied())
                .map(OsString::from)
                .collect();
            let Ok(Parsed::Matches(matches)) = parse(&root, &args) else {
                panic!("{words:?} parses");
            };
            let Cli {
                verb: Some(crate::Verb::Setup(setup)),
            } = typed::<Cli>(&root, &matches).expect("typed")
            else {
                panic!("{words:?} is setup");
            };
            super::removal_alone(&root, &setup)
        };
        for (words, reason) in [
            (
                &["--remove", "--notes", "x"][..],
                "--notes does not stand with --remove: a removal leaves the notes folder",
            ),
            (
                &["--remove", "--plugin", "x"],
                "--plugin does not stand with --remove: a removal reads no plugin folder",
            ),
        ] {
            match setup(words) {
                Err(Failure::Usage {
                    reason: found,
                    page,
                    ..
                }) => {
                    assert_eq!(found, reason, "{words:?}");
                    assert_eq!(page, "bilbo setup --help");
                }
                other => panic!("{words:?}: {other:?}"),
            }
        }
        assert!(setup(&["--remove", "--codex", "x"]).is_ok());
        assert!(setup(&["--notes", "x", "--plugin", "y"]).is_ok());
    }

    const CONFIG: &str = "/home/me/.config/bilbo/config.toml";
    const CONFIG_TEXT: &str = "setup.notes = \"\"\n";

    #[derive(Clone, Copy)]
    struct Found<'a> {
        only: Option<&'static str>,
        extra: Option<(&'static str, &'static str)>,
        said: &'a Rc<RefCell<Vec<String>>>,
    }

    struct Rig {
        calls: RefCell<Vec<String>>,
        checks: RefCell<usize>,
        reads: RefCell<Vec<PathBuf>>,
        refuse: bool,
    }

    impl Rig {
        fn new(refuse: bool) -> Rig {
            Rig {
                calls: RefCell::new(Vec::new()),
                checks: RefCell::new(0),
                reads: RefCell::new(Vec::new()),
                refuse,
            }
        }

        fn drive(
            &self,
            words: &[&str],
            agy_off: bool,
        ) -> Result<crate::console::outcome::Outcome, Failure> {
            self.drive_as(words, agy_off, None)
        }

        fn drive_as(
            &self,
            words: &[&str],
            agy_off: bool,
            answers: Option<&str>,
        ) -> Result<crate::console::outcome::Outcome, Failure> {
            self.drive_found(
                words,
                agy_off,
                answers,
                Found {
                    only: None,
                    extra: None,
                    said: &Rc::new(RefCell::new(Vec::new())),
                },
            )
        }

        fn drive_found(
            &self,
            words: &[&str],
            agy_off: bool,
            answers: Option<&str>,
            found: Found<'_>,
        ) -> Result<crate::console::outcome::Outcome, Failure> {
            let root = bilbo();
            let args: Vec<OsString> = std::iter::once("bilbo")
                .chain(words.iter().copied())
                .map(OsString::from)
                .collect();
            let Ok(Parsed::Matches(matches)) = parse(&root, &args) else {
                panic!("{words:?} parses");
            };
            let Cli {
                verb: Some(crate::Verb::Setup(setup)),
            } = typed::<Cli>(&root, &matches).expect("typed")
            else {
                panic!("{words:?} is setup");
            };
            let var: crate::console::env::Var = Rc::new(move |name| match name {
                "HOME" => Some(OsString::from("/home/me")),
                "BILBO_SETUP_AGY_ENABLED" if agy_off => Some(OsString::from("false")),
                other => found
                    .extra
                    .filter(|(name, _)| *name == other)
                    .map(|(_, value)| OsString::from(value)),
            });
            let kinds = kind_keys();
            let providers = provider_keys();
            let simulated = |path: &Path| {
                if path == Path::new(CONFIG) {
                    Ok(CONFIG_TEXT.as_bytes().to_vec())
                } else {
                    Err(io::Error::from(io::ErrorKind::NotFound))
                }
            };
            let loaded = settings::load(&*var, &simulated, &kinds, &providers).expect("settings");
            let mut env = Env {
                var,
                who: if answers.is_some() {
                    Who::Person
                } else {
                    Who::Nobody
                },
                stdin: Box::new(io::Cursor::new(
                    answers.unwrap_or_default().as_bytes().to_vec(),
                )),
                notice: {
                    let said = Rc::clone(found.said);
                    Box::new(move |message| said.borrow_mut().extend(message.plain_lines()))
                },
                ..Env::quiet()
            };
            let person = answers.is_some();
            let find = |value: &OsStr, _: &OsStr| {
                let value = value.to_string_lossy().into_owned();
                let again = self.calls.borrow().contains(&value);
                self.calls.borrow_mut().push(value.clone());
                match found.only {
                    Some(only) => {
                        (value == only).then(|| PathBuf::from(format!("/opt/tools/{only}")))
                    }
                    None => (value == "codex" && again).then(|| PathBuf::from("/opt/tools/codex")),
                }
            };
            let agent =
                |_: &'static str, _: PathBuf, _: Option<&Path>, _: &Section| -> Box<dyn Agent> {
                    panic!("a tool the first lookup missed was found by a second")
                };
            let scheduler =
                |_: PathBuf, _: PathBuf, _: &Section| -> Box<dyn Scheduler> { panic!("no timer") };
            let save = |_: &Settings, _: &Path| notes::Answer::Already;
            let table = |_: &Follow| -> String { panic!("no table is written") };
            let count = |_: &Path, _: &str| Count::Unreadable;
            let apps = |_: &Vars<'_>| -> Vec<Box<dyn Listed>> { Vec::new() };
            let kept_out = |_: Option<&Path>, _: &Path| -> Option<PathBuf> { None };
            let offers = |_: &Settings, _: &Vars<'_>| -> Result<Offered, Failure> {
                assert!(person, "a run with nobody lists no offer");
                let offers = vec![Offer {
                    text: "through Claude Code and its own login".to_owned(),
                    provider: "anthropic",
                    way: bilbo_llm::model::Way::Tool,
                    via_key: "llm.anthropic.via",
                    via: "\"tool\"".to_owned(),
                    via_now: false,
                    model_key: "llm.anthropic.model",
                    model: "claude-sonnet-5-5".to_owned(),
                    now: false,
                    command: None,
                    tool: Some(ToolWay {
                        key: "llm.anthropic.tool.program",
                        program: "claude".to_owned(),
                        set: false,
                        found: None,
                        show: |program| format!("'{program}'"),
                    }),
                }];
                Ok(Offered { offers, way: None })
            };
            let vias = |_: &Settings,
                        _: &Vars<'_>|
             -> Result<Option<(&'static str, &'static str)>, Failure> {
                assert!(person, "a run with nobody looks at no variable");
                Ok(None)
            };
            let check = |_: &Layout| {
                *self.checks.borrow_mut() += 1;
                if self.refuse {
                    Err(StoreError::Missing("the store cannot be used".to_owned()))
                } else {
                    Ok(())
                }
            };
            let read = |path: &Path| {
                self.reads.borrow_mut().push(path.to_path_buf());
                simulated(path)
            };
            let hand = Hand {
                kind: "markdown",
                sessions: "session",
                shell: "/bin/sh",
                save: &save,
                table: &table,
                count: &count,
                apps: &apps,
                kept_out: &kept_out,
                offers: &offers,
                vias: &vias,
                schedule: None,
                kinds: &kinds,
                providers: &providers,
                agent: &agent,
                scheduler: &scheduler,
                find: &find,
                check: &check,
                read: &read,
            };
            run(&root, &setup, &mut env, &loaded, &hand)
        }
    }

    #[test]
    fn each_program_is_looked_up_once_in_a_setup_and_in_a_removal() {
        for words in [&["setup"][..], &["setup", "--remove"]] {
            let rig = Rig::new(false);
            let done = rig.drive(words, true).expect("a run");
            assert_eq!(*rig.calls.borrow(), ["claude", "codex", "agy"], "{words:?}");
            let rows = done.stdout(&View::PLAIN);
            assert!(rows.contains("codex is not on PATH"), "{words:?}: {rows}");
            if !words.contains(&"--remove") {
                assert!(
                    rows.starts_with("notes\tskipped\tsetup.notes is empty\n"),
                    "{rows}"
                );
            }
            assert!(
                rows.contains("setup.agy.enabled is false"),
                "{words:?}: {rows}"
            );
            if words.contains(&"--remove") {
                assert_eq!(*rig.checks.borrow(), 0);
                assert!(rig.reads.borrow().is_empty());
            } else {
                assert_eq!(*rig.checks.borrow(), 1);
                assert_eq!(
                    *rig.reads.borrow(),
                    [PathBuf::from("/home/me/.config/bilbo/config.toml")]
                );
            }
        }
    }

    #[test]
    fn nothing_is_looked_up_for_a_run_that_is_refused() {
        let rig = Rig::new(false);
        let refused = rig
            .drive(&["setup", "--plugin", "relative"], false)
            .expect_err("a relative plugin folder is refused");
        assert_eq!(
            refused.stderr_lines(&View::PLAIN),
            ["bilbo: --plugin is not an absolute path: relative"]
        );
        assert!(rig.calls.borrow().is_empty());
        let rig = Rig::new(true);
        let refused = rig
            .drive(&["setup"], false)
            .expect_err("the store's check refuses");
        assert_eq!(
            refused.stderr_lines(&View::PLAIN),
            ["bilbo: the store cannot be used"]
        );
        assert!(rig.calls.borrow().is_empty());
        assert_eq!(*rig.checks.borrow(), 1);
    }

    #[test]
    fn ask_stands_with_no_removal_and_needs_a_person() {
        let args = |words: &[&str]| {
            let root = bilbo();
            let argv: Vec<OsString> = ["bilbo", "setup"]
                .into_iter()
                .chain(words.iter().copied())
                .map(OsString::from)
                .collect();
            let Ok(Parsed::Matches(matches)) = parse(&root, &argv) else {
                panic!("{words:?} parses");
            };
            let Cli {
                verb: Some(crate::Verb::Setup(setup)),
            } = typed::<Cli>(&root, &matches).expect("typed")
            else {
                panic!("{words:?} is setup");
            };
            (root, setup)
        };
        let env = |who| Env {
            who,
            ..Env::quiet()
        };
        for (words, who, reason) in [
            (
                &["--ask", "--remove"][..],
                Who::Person,
                "--ask does not stand with --remove: a removal asks nothing",
            ),
            (
                &["--ask", "--remove"],
                Who::Nobody,
                "--ask does not stand with --remove: a removal asks nothing",
            ),
            (
                &["--ask"],
                Who::Nobody,
                "--ask needs a person at a terminal; bilbo config set <key> <value> changes an answer anywhere",
            ),
        ] {
            let (root, setup) = args(words);
            match super::ask_alone(&root, &setup, &env(who)) {
                Err(Failure::Usage {
                    reason: found,
                    page,
                    ..
                }) => {
                    assert_eq!(found, reason, "{words:?}");
                    assert_eq!(page, "bilbo setup --help");
                }
                other => panic!("{words:?}: {other:?}"),
            }
        }
        let (root, setup) = args(&["--ask"]);
        assert!(super::ask_alone(&root, &setup, &env(Who::Person)).is_ok());
        let (root, setup) = args(&[]);
        assert!(super::ask_alone(&root, &setup, &env(Who::Nobody)).is_ok());
    }

    #[test]
    fn a_tool_that_appears_while_a_person_answers_is_not_installed() {
        let rig = Rig::new(false);
        let done = rig
            .drive_as(&["setup", "--ask"], true, Some(&"\n".repeat(40)))
            .expect("a run");
        assert_eq!(*rig.calls.borrow(), ["claude", "codex", "agy", "claude"]);
        let rows = done.stdout(&View::PLAIN);
        assert!(rows.contains("codex is not on PATH"), "{rows}");
        assert!(
            rows.starts_with("notes\tskipped\tsetup.notes is empty\n"),
            "{rows}"
        );
    }

    #[test]
    fn question_1_is_asked_about_the_tool_the_lookup_found_under_its_own_switch() {
        for (tool, line, variable) in [
            ("claude", "1  Claude Code", "BILBO_SETUP_CLAUDE_ENABLED"),
            (
                "codex",
                "1  Codex, where bilbo also trusts the plugin's hooks",
                "BILBO_SETUP_CODEX_ENABLED",
            ),
            ("agy", "1  AGY", "BILBO_SETUP_AGY_ENABLED"),
        ] {
            let said = Rc::new(RefCell::new(Vec::new()));
            let rig = Rig::new(false);
            let found = Found {
                only: Some(tool),
                extra: None,
                said: &said,
            };
            let done = rig
                .drive_found(&["setup"], false, Some(""), found)
                .expect("a run");
            assert_eq!(done.stdout(&View::PLAIN), "", "{tool}");
            let lines = said.borrow().clone();
            let at = lines
                .iter()
                .position(|found| found == "bilbo: Which tools should get bilbo's plugin?")
                .unwrap_or_else(|| panic!("{tool}: {lines:?}"));
            assert_eq!(lines[at + 1], format!("bilbo: {line}"), "{tool}");
            assert!(
                !lines[at + 2].starts_with("bilbo: 2  "),
                "{tool}: {lines:?}"
            );

            let said = Rc::new(RefCell::new(Vec::new()));
            let rig = Rig::new(false);
            let found = Found {
                only: Some(tool),
                extra: Some((variable, "false")),
                said: &said,
            };
            rig.drive_found(&["setup", "--ask"], false, Some(""), found)
                .expect("a run");
            let lines = said.borrow().clone();
            let key = format!("setup.{tool}.enabled");
            assert!(
                lines.contains(&format!(
                    "bilbo: {variable} is set and wins over {key}: setup leaves it and does not ask"
                )),
                "{tool}: {lines:?}"
            );
            assert!(
                !lines.contains(&"bilbo: Which tools should get bilbo's plugin?".to_owned()),
                "{tool}: {lines:?}"
            );
        }
    }
}
