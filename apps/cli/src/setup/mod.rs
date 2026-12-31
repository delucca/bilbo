pub mod answers;
pub mod carried;
pub mod draw;
pub mod drive;
pub mod folders;
pub mod keyfile;
pub mod landing;
pub mod lister;
#[cfg(test)]
pub mod machine;
pub mod notes;
pub mod plan;
pub mod screen;
#[cfg(test)]
pub mod scripted;
pub mod texts;
pub mod view;

use std::cell::{Cell, RefCell};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use bilbo_derive::keys::ENABLED;
use bilbo_entries::follows::Follow;
use bilbo_llm::keys::PROVIDER;
use bilbo_settings::error::Error;
use bilbo_settings::file::File;
use bilbo_settings::folder;
use bilbo_settings::key::{Flag, Key, Origin, Resolved, Source};
use bilbo_setup::keys::Section;
use bilbo_setup::plugin::Agent;
use bilbo_setup::report::{Report, Status};
use bilbo_setup::secret::{self, Held, Holder, Saved as Kept, Slot, Trouble};
use bilbo_setup::steps::{self, Ports, Request, Taken, Taking, Timing, Tool, Way};
use bilbo_setup::suggest::{self, Listed};
use bilbo_setup::timer::Scheduler;
use bilbo_store::entries::StoreError;
use bilbo_store::layout::Layout;
use bilbo_store::segments::Store;
use clap::Command;
use clap::builder::NonEmptyStringValueParser;

use self::answers::{Offer, Offered};
use self::drive::Reader;
use self::folders::Guard;
use self::landing::Made;
use self::landing::{Landing, Saved, Stopped};
use self::lister::{KeptOut, Lister};
use self::screen::{
    Command as Cmd, Decided, InForce, KeyDone, KeyEnd, Linked, Looks, ModelNow, Now, Place, Probed,
    Provider, Scheduler as Sched, Suggested, Table, ToolNow,
};
use self::texts::name_of;
use crate::console::args::{usage, usage_said};
use crate::console::env::{Env, Var};
use crate::console::frame::Block;
use crate::console::message::{Message, Piece, sanitize};
use crate::console::outcome::{Exit, Failure, Outcome};
use crate::console::settings::{
    self, FOLLOW, FOLLOW_TOOLS, Group, KindKey, SETUP_AGY_ENABLED, SETUP_AGY_PROGRAM,
    SETUP_CLAUDE_ENABLED, SETUP_CLAUDE_PROGRAM, SETUP_CODEX_ENABLED, SETUP_CODEX_PROGRAM,
    SETUP_NOTES, SETUP_PLUGIN, SETUP_TIMER_LOGS, Settings, folder_variables,
};
use crate::console::theme::Mark;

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
    #[arg(long, help = "Ask the questions again using your current settings")]
    pub ask: bool,
    #[arg(long, help = "Remove the plugin, timers and any API keys bilbo saved")]
    pub remove: bool,
}

const PAGE: &str = "\
Output:
  <step> <status> <detail>   plain output and --remove use tab-separated rows
  <status>  installed, updated, kept, removed, absent, skipped or failed

Exit:
  0  no step failed
  1  setup was cancelled, a step failed or bilbo couldn't save the API key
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

pub struct Keeper<'a> {
    pub program: &'static str,
    pub hold: &'a dyn Fn(PathBuf, &Section) -> Box<dyn Holder + Send>,
}

pub struct Hand<'a> {
    pub kind: &'a str,
    pub sessions: &'a str,
    pub shell: &'a str,
    pub save: &'a dyn Fn(&Settings, &Path) -> notes::Answer,
    pub table: &'a dyn Fn(&Follow) -> String,
    pub ruled: &'a answers::Ruled<'a>,
    pub apps: &'a dyn Fn(&Vars<'_>) -> Vec<Box<dyn Listed>>,
    pub kept_out: fn(Option<&Path>, &Path) -> Option<String>,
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
    pub keeper: Option<Keeper<'a>>,
    pub names: &'a [&'static str],
    pub derive_kinds: &'a dyn Fn(&[String]) -> Result<(), crate::console::args::Misuse>,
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
    } else if settings.derive.named.value.is_empty() && settings.derive.all.value.is_empty() {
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
    let service = settings.setup.key_service.value.clone();
    let slots = |names: &[&str]| -> Vec<Slot> {
        names
            .iter()
            .map(|name| Slot {
                service: service.clone(),
                account: (*name).to_owned(),
            })
            .collect()
    };
    let mut keys = Vec::new();
    if let Some(keeper) = &hand.keeper
        && let Some(found) = (hand.find)(OsStr::new(keeper.program), path)
    {
        keys.push(Taken {
            holder: (keeper.hold)(found, &settings.setup_timer),
            slots: slots(hand.names),
        });
    }
    keys.push(Taken {
        holder: Box::new(keyfile::KeyFile::new(
            settings.layout(),
            settings.config.value.clone(),
            hand.shell,
        )),
        slots: slots(hand.names),
    });
    let report = steps::remove(&Taking {
        tools,
        scheduler,
        keys,
        service,
    });
    let layout = settings.layout();
    let mut said = Vec::new();
    for line in &report.lines {
        if texts::TOOLS.contains(&line.step)
            && matches!(line.status, Status::Removed | Status::Absent)
            && let Err(sentence) = carried::clear(&layout, line.step)
        {
            said.push(Message::warning(&sentence));
        }
    }
    let failed = view::failed(&report, true);
    let rows = report.clone();
    let mut outcome = Outcome::new(view::rows(&report, &crate::console::view::View::PLAIN))
        .with_human(move |view| view::rows(&rows, view))
        .on_every_terminal();
    let refused = failed.is_some();
    said.extend(failed);
    if !said.is_empty() {
        outcome = outcome.with_diagnostics(said);
    }
    if refused {
        outcome = outcome.with_exit(Exit::Refused);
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
    let said = if args.remove {
        Message::error("--ask does not stand with --remove: a removal asks nothing")
    } else if env.terminal.is_none() {
        Message::made_of(
            Mark::Error,
            &[
                Piece::Words("--ask needs a person at a terminal; "),
                Piece::Command("bilbo config set <key> <value>"),
                Piece::Words(" changes an answer anywhere"),
            ],
        )
    } else {
        return Ok(());
    };
    Err(usage_said(root, &said, Some("setup")))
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
    unit: Option<Settings>,
    scheduler: Timing,
}

fn steps_of(
    env: &Env,
    hand: &Hand<'_>,
    gone: Gone<'_>,
    starting: &dyn Fn(&'static str),
    made: Rc<Cell<bool>>,
) -> Result<Ran, Failure> {
    let Gone {
        settings,
        programs,
        plugin,
        checked,
        found,
        unit,
        scheduler,
    } = gone;
    let Checked {
        decision,
        logs,
        codex_home,
        ..
    } = checked;
    let own = env
        .program
        .as_ref()
        .and_then(|program| fs::canonicalize(program).ok());
    let section = settings.setup_timer.clone();
    let tools = tools_of(
        found,
        settings,
        programs,
        hand,
        codex_home.as_deref(),
        &section,
    );

    let carried = carried_variables(env);
    let unit_var = carrying(&carried);
    let unit = match unit {
        Some(unit) => unit,
        None => settings::load(&unit_var, hand.read, hand.kinds, hand.providers)?,
    };

    let request = Request {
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
        made,
    };
    let layout = settings.layout();
    let chosen = plugin.value.clone().map(canonical_or_given);
    let placed = |step: &'static str| match &chosen {
        Some(folder) => Ok(folder.clone()),
        None => carried::place(&layout, step),
    };
    let ports = Ports {
        notes: Box::new(keeper),
        tools,
        scheduler,
        starting,
        plugin: &placed,
    };
    let report = steps::run(&request, &ports);
    drop(ports);
    let said = said.borrow().clone();
    Ok(Ran { report, said })
}

fn finish(env: &Env, hand: &Hand<'_>, gone: Gone<'_>) -> Result<Outcome, Failure> {
    let Ran { report, said } = steps_of(env, hand, gone, &|_| {}, Rc::new(Cell::new(false)))?;
    let failed = view::failed(&report, false);
    let rows = report.clone();
    let mut outcome = Outcome::new(view::rows(&report, &crate::console::view::View::PLAIN))
        .with_human(move |view| view::rows(&rows, view))
        .on_every_terminal();
    let mut diagnostics = said;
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
    if env.terminal.is_some() {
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
    let scheduler = timing_of(hand, &path, checked.units.as_deref(), &settings.setup_timer);
    finish(
        env,
        hand,
        Gone {
            settings,
            programs: programs.each_ref(),
            plugin: &plugin,
            checked,
            found,
            unit: None,
            scheduler,
        },
    )
}

struct Loaded {
    settings: Settings,
    unit: Settings,
    programs: [Resolved<PathBuf>; 3],
    plugin: Resolved<Option<PathBuf>>,
    notes: Resolved<Option<PathBuf>>,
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
    Ok(Loaded {
        settings,
        unit,
        programs,
        plugin,
        notes,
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
            fault: bilbo_settings::fault::Fault::new(error),
        })),
    }
}

fn variable_of(origin: &Origin, key: &'static str) -> Option<(&'static str, &'static str)> {
    match origin {
        Origin::Variable(name) => Some((*name, key)),
        _ => None,
    }
}

fn decided(notes: &Resolved<Option<PathBuf>>) -> Resolved<Option<PathBuf>> {
    Resolved {
        value: notes.value.clone(),
        origin: Origin::File {
            path: PathBuf::new(),
            line: 0,
        },
    }
}

fn control_in(path: &Path) -> Option<char> {
    String::from_utf8_lossy(path.as_os_str().as_bytes())
        .chars()
        .find(|found| found.is_control())
}

pub fn two_folders(root: &Command, args: &Args, env: &Env) -> Result<(), Failure> {
    let (Some(text), true) = (&args.notes, env.terminal.is_some()) else {
        return Ok(());
    };
    let set = SETUP_NOTES
        .about
        .variable
        .and_then(|variable| (env.var)(variable))
        .is_some_and(|value| !value.is_empty());
    if !set {
        return Ok(());
    }
    let none = File::default();
    let source = Source {
        var: &*env.var,
        file: &none,
    };
    let flag = Flag::parse(&SETUP_NOTES, &source, "--notes", text).map_err(Failure::from)?;
    let Ok(named) = SETUP_NOTES.resolve(&source) else {
        return Ok(());
    };
    let Origin::Variable(variable) = &named.origin else {
        return Ok(());
    };
    let flagged = named.clone().with_flag(Some(flag));
    let (Some(flagged), Some(named_folder)) = (&flagged.value, &named.value) else {
        return Ok(());
    };
    if notes::canonical_of(flagged) == notes::canonical_of(named_folder) {
        return Ok(());
    }
    Err(usage(root, texts::notes_two(variable), Some("setup")))
}

fn kinds_named(
    check: &dyn Fn(&[String]) -> Result<(), crate::console::args::Misuse>,
    named: &[String],
) -> Result<(), Failure> {
    check(named).map_err(|misuse| Failure::Misconfigured(misuse.message()))
}

fn agents_folder(
    first: &Loaded,
    hand: &Hand<'_>,
    config: &Path,
) -> Result<notes::Decision, Failure> {
    let settings = &first.settings;
    let decision = notes::decide(
        &decided(&first.notes),
        &settings.follow.value,
        hand.kind,
        config,
    );
    if let notes::Plan::Failed(sentence) = &decision.plan {
        return Err(Failure::Refused(sanitize(sentence)));
    }
    if decision.plan == notes::Plan::Skip {
        return Ok(decision);
    }
    let canonical = notes::canonical_of(&decision.folder);
    for path in [&decision.folder, &canonical] {
        if let Some(found) = control_in(path) {
            return Err(Failure::Refused(sanitize(&texts::control(path, found))));
        }
    }
    let spellable = |path: &Path| path.to_str().is_some();
    if (!spellable(&decision.folder) && !spellable(&canonical))
        || (decision.plan == notes::Plan::Save && !spellable(&canonical))
    {
        return Err(Failure::Refused(texts::unspellable()));
    }
    let layout = settings.layout();
    for path in [&decision.folder, &canonical] {
        if Store::is_inside_root(&layout, path).map_err(unlooked)? {
            return Err(Failure::Refused(sanitize(&texts::in_root(
                &decision.folder,
                &settings.root.value,
            ))));
        }
    }
    for other in settings
        .follow
        .value
        .iter()
        .filter(|follow| follow.kind.as_deref() == Some(hand.kind))
    {
        let held = notes::canonical_of(&other.path);
        if held == canonical {
            continue;
        }
        if held.starts_with(&canonical) {
            return Err(Failure::Refused(sanitize(&texts::holds_read_only(
                &decision.folder,
                &other.path,
            ))));
        }
        if canonical.starts_with(&held) {
            return Err(Failure::Refused(sanitize(&texts::inside_read_only(
                &decision.folder,
                &other.path,
            ))));
        }
    }
    Ok(decision)
}

struct Disk<'a> {
    hand: &'a Hand<'a>,
    var: Var,
    home: Option<PathBuf>,
    usual: Vec<PathBuf>,
}

impl Looks for Disk<'_> {
    fn kept_out(&self, path: &Path) -> Option<String> {
        (self.hand.kept_out)(self.home.as_deref(), path)
    }

    fn link(&self, path: &Path) -> Linked {
        (lister::real().link)(path)
    }

    fn probe(&self, path: &Path) -> Probed {
        lister::probe(path)
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        notes::canonical_of(path)
    }

    fn found(&self) -> Vec<Suggested> {
        let apps = (self.hand.apps)(&*self.var);
        let listed: Vec<&dyn Listed> = apps.iter().map(|app| &**app).collect();
        suggest::folders(
            &listed,
            &self.usual,
            &[],
            &|path| match folders::guarded_with_link(self, path) {
                Guard::Place(_) => Some(path.to_path_buf()),
                Guard::Unknown => None,
                Guard::Free => match lister::probe(&folders::resolve(path)) {
                    Probed::Folder(canonical) => Some(canonical),
                    _ => None,
                },
            },
        )
        .into_iter()
        .map(|one| Suggested {
            path: one.canonical,
            hint: one.app,
        })
        .collect()
    }
}

fn timing_of(hand: &Hand<'_>, path: &OsString, units: Option<&Path>, section: &Section) -> Timing {
    match &hand.schedule {
        None => Timing::Absent,
        Some(schedule) => match (hand.find)(OsStr::new(schedule.program), path) {
            Some(found) => Timing::Has((hand.scheduler)(
                found,
                units.map(Path::to_path_buf).unwrap_or_default(),
                section,
            )),
            None => Timing::Missing {
                program: schedule.program,
                status: schedule.missing,
            },
        },
    }
}

fn stopped(message: Message) -> Outcome {
    Outcome::new(String::new())
        .with_diagnostics(vec![message])
        .with_exit(Exit::Config)
}

fn spoken(step: &str) -> Option<String> {
    match step {
        "notes" => Some(texts::SPIN_NOTES.to_owned()),
        "claude" | "codex" | "agy" => Some(texts::spin_adding(name_of(step))),
        "codex-hooks" => Some(texts::SPIN_CODEX.to_owned()),
        "refresh-timer" => Some(texts::SPIN_TIMERS.to_owned()),
        _ => None,
    }
}

fn account_of<'a>(offered: &'a Offered, provider: &str, api: bool) -> Option<&'a Offer> {
    offered
        .offers
        .iter()
        .find(|offer| offer.provider == provider && offer.tool.is_none() == api)
}

struct Facts<'a> {
    first: &'a Loaded,
    sessions: Vec<answers::SessionNow>,
    decision: &'a notes::Decision,
    offered: &'a Offered,
    found: &'a [Option<PathBuf>; 3],
    scheduler: Sched,
    home: PathBuf,
    holder: &'a dyn Holder,
    keyfile: &'a keyfile::KeyFile,
    keeper: Option<&'static str>,
    tables: Vec<Table>,
    via: Named,
}

fn place_of(facts: &Facts<'_>, hand: &Hand<'_>, provider: &str) -> Place {
    match facts.keeper {
        Some("security") => Place::Keychain,
        Some(_) => Place::Keyring,
        None => Place::File {
            path: facts.keyfile.path(provider),
            lacks: match hand.keeper.as_ref().map(|keeper| keeper.program) {
                Some("security") => "keychain",
                _ => "keyring",
            },
        },
    }
}

fn model_of(facts: &Facts<'_>, hand: &Hand<'_>) -> ModelNow {
    let first = facts.first;
    let (settings, unit) = (&first.settings, &first.unit);
    let service = &settings.setup.key_service.value;
    let provider = unit.llm.provider.value.clone();
    let way = facts.offered.way;
    let in_force = hand.names.iter().find(|name| **name == provider).map_or(
        InForce::Nothing,
        |name| match way {
            Some("tool") => InForce::Login(name),
            Some(_) => InForce::Api(name),
            None => InForce::Nothing,
        },
    );
    let login_found = facts
        .offered
        .offers
        .iter()
        .filter_map(|offer| offer.tool.as_ref())
        .any(|tool| {
            tool.found.is_some()
                && (!tool.program.contains('/') || Path::new(&tool.program).is_absolute())
        });
    let providers = hand
        .names
        .iter()
        .filter_map(|name| {
            let offer = account_of(facts.offered, name, true)?;
            let slot = Slot {
                service: service.clone(),
                account: (*name).to_owned(),
            };
            let held = offer
                .command
                .as_ref()
                .map(|way| way.value.clone())
                .unwrap_or_default();
            let command = if held.is_empty() {
                Cmd::Empty
            } else if facts.holder.command(&slot).as_ref() == Some(&held) {
                Cmd::Setup
            } else {
                Cmd::Own
            };
            Some(Provider {
                word: name,
                model: offer.model.clone(),
                command,
                place: place_of(facts, hand, name),
            })
        })
        .collect();
    let variable = variable_of(&settings.derive.enabled.origin, ENABLED.about.name)
        .or_else(|| variable_of(&settings.llm.provider.origin, PROVIDER.about.name))
        .or(facts.via)
        .map(|(name, _)| name.to_owned());
    ModelNow {
        undecided: !matches!(settings.derive.enabled.origin, Origin::File { .. }),
        variable,
        enabled: unit.derive.enabled.value,
        provider: (!provider.is_empty()).then_some(provider),
        all: unit.derive.all.value.clone(),
        names: unit.derive.named.value.clone(),
        not_in: unit.derive.left_out.value.clone(),
        login_found,
        in_force,
        providers,
    }
}

fn tables_of(first: &Loaded, disk: &Disk<'_>) -> Vec<Table> {
    folders::tables(disk, &first.settings.follow.value)
}

fn gathered(args: &Args, facts: &Facts<'_>, hand: &Hand<'_>, env: &Env) -> Result<Now, Failure> {
    let first = facts.first;
    let settings = &first.settings;
    let none = File::default();
    let session_of = |word: &str| {
        facts
            .sessions
            .iter()
            .find(|session| session.word == word)
            .map(|session| notes::canonical_of(&session.path))
    };
    let apart = |name: &str| {
        if Some(name) == SETUP_NOTES.about.variable {
            None
        } else {
            (env.var)(name)
        }
    };
    let default_notes = SETUP_NOTES
        .resolve(&Source {
            var: &apart,
            file: &none,
        })?
        .value
        .map(|path| notes::canonical_of(&path))
        .unwrap_or_default();
    let decision = facts.decision;
    let tool = |word: &'static str, on: &Resolved<bool>, at: usize| ToolNow {
        word,
        found: facts.found[at].is_some(),
        enabled: on.value,
        switch: match &on.origin {
            Origin::Default => Decided::Undecided,
            Origin::Variable(name) => Decided::Variable {
                name: (*name).to_owned(),
            },
            _ => Decided::Set,
        },
        sessions: session_of(word),
    };
    let minutes = |every: std::time::Duration| every.as_secs() / 60;
    Ok(Now {
        ask: args.ask,
        home: facts.home.clone(),
        config: settings.config.value.clone(),
        root: settings.root.value.clone(),
        root_id: notes::canonical_of(&settings.root.value),
        default_notes,
        notes: (decision.plan != notes::Plan::Skip).then(|| notes::canonical_of(&decision.folder)),
        session: hand.sessions.to_owned(),
        markdown: hand.kind.to_owned(),
        tools: vec![
            tool("claude", &settings.setup.claude_enabled, 0),
            tool("codex", &settings.setup.codex_enabled, 1),
            tool("agy", &settings.setup.agy_enabled, 2),
        ],
        declares: !matches!(settings.follow.origin, Origin::Default),
        tables: facts.tables.clone(),
        model: model_of(facts, hand),
        refresh: minutes(settings.setup_timer.refresh_every.value),
        derive: minutes(settings.setup_timer.derive_every.value),
        scheduler: facts.scheduler.clone(),
        most: settings.setup.complete_most.value,
        names: settings.setup.complete_names.value,
        suggested: matches!(settings.setup.suggest.origin, Origin::Default),
    })
}

fn sessions_of(env: &Env, hand: &Hand<'_>) -> Result<Vec<answers::SessionNow>, Failure> {
    let none = File::default();
    let source = Source {
        var: &*env.var,
        file: &none,
    };
    Ok(FOLLOW
        .resolve(&source)?
        .value
        .into_iter()
        .filter(|follow| follow.kind.as_deref() == Some(hand.sessions))
        .zip(FOLLOW_TOOLS)
        .map(|(follow, word)| answers::SessionNow {
            word,
            path: follow.path,
        })
        .collect())
}

fn notes_written(notes: &Resolved<Option<PathBuf>>, folder: Option<&Path>) -> bool {
    match (&notes.origin, folder) {
        (_, None) | (Origin::Variable(_), _) => false,
        (Origin::File { .. }, Some(folder)) => {
            notes.value.as_deref().map(notes::canonical_of) != Some(notes::canonical_of(folder))
        }
        _ => true,
    }
}

fn asked_of(now: &Now, facts: &Facts<'_>) -> answers::Now {
    let settings = &facts.first.settings;
    let decision = facts.decision;
    let folder = (decision.plan != notes::Plan::Skip).then(|| decision.folder.clone());
    let write = notes_written(&settings.setup.notes, folder.as_deref());
    let tool = |at: usize, switch: &'static Key<bool>, on: &Resolved<bool>| answers::ToolNow {
        word: now.tools[at].word,
        switch,
        enabled: now.tools[at].enabled,
        origin: on.origin.clone(),
    };
    answers::Now {
        ask: now.ask,
        session: now.session.clone(),
        markdown: now.markdown.clone(),
        tools: vec![
            tool(0, &SETUP_CLAUDE_ENABLED, &settings.setup.claude_enabled),
            tool(1, &SETUP_CODEX_ENABLED, &settings.setup.codex_enabled),
            tool(2, &SETUP_AGY_ENABLED, &settings.setup.agy_enabled),
        ],
        follow: settings.follow.origin.clone(),
        sessions: facts.sessions.clone(),
        list: settings.follow.value.clone(),
        notes: answers::NotesNow {
            key: SETUP_NOTES.about.name,
            destination: folder,
            write,
        },
        ai: answers::AiNow {
            enabled_key: ENABLED.about.name,
            enabled: now.model.enabled,
            provider_key: PROVIDER.about.name,
            provider: now.model.provider.clone().unwrap_or_default(),
            offers: facts.offered.offers.clone(),
        },
    }
}

struct Ran {
    report: Report,
    said: Vec<Message>,
}

fn asking(
    args: &Args,
    env: &Env,
    settings: &Settings,
    hand: &Hand<'_>,
    path: &OsString,
) -> Result<Outcome, Failure> {
    let config = settings.config.value.clone();
    let read = read_config(hand, &config)?;
    let carried = carried_variables(env);
    let unit_var = carrying(&carried);
    let first = loaded(args, env, hand, &read.bytes, &config, &unit_var)?;
    let decision = agents_folder(&first, hand, &config)?;
    let checked = preflight(&first.settings, env, hand, &decided(&first.notes), false)?;
    let keyfile = keyfile::KeyFile::new(first.settings.layout(), config.clone(), hand.shell);
    for name in hand.names {
        let clash = keyfile
            .clashes(name)
            .map_err(|trouble| Failure::Config(sanitize(&trouble.to_string())))?;
        if clash {
            return Err(Failure::Config(sanitize(
                &Trouble::Config(keyfile.path(name)).to_string(),
            )));
        }
    }
    kinds_named(hand.derive_kinds, &first.unit.derive.all.value)?;

    let found = found_of(path, first.programs.each_ref(), hand);
    let mut offered = (hand.offers)(&first.unit, &unit_var)?;
    for offer in &mut offered.offers {
        if let Some(tool) = &mut offer.tool {
            tool.found = (hand.find)(OsStr::new(&tool.program), path)
                .and_then(|found| found.into_os_string().into_string().ok());
        }
    }
    let timing = timing_of(
        hand,
        path,
        checked.units.as_deref(),
        &first.settings.setup_timer,
    );
    let store_program = hand.keeper.as_ref().and_then(|keeper| {
        (hand.find)(OsStr::new(keeper.program), path).map(|found| (keeper, found))
    });
    let make_holder = || -> Box<dyn Holder + Send> {
        match &store_program {
            Some((keeper, found)) => (keeper.hold)(found.clone(), &first.settings.setup_timer),
            None => Box::new(keyfile::KeyFile::new(
                first.settings.layout(),
                config.clone(),
                hand.shell,
            )),
        }
    };
    let holder = make_holder();
    let looker = make_holder();
    let service = first.settings.setup.key_service.value.clone();
    let home_found = folder::home(&*env.var)
        .ok()
        .map(|home| fs::canonicalize(&home).unwrap_or(home));
    let disk = Disk {
        hand,
        var: env.var.clone(),
        home: home_found.clone(),
        usual: first
            .settings
            .setup
            .suggest
            .value
            .iter()
            .filter_map(|text| folder::typed(text, &*env.var).ok())
            .collect(),
    };
    let scheduler = match &timing {
        Timing::Absent => Sched::NoSystem,
        Timing::Missing { program, .. } => Sched::NoProgram((*program).to_owned()),
        Timing::Has(_) | Timing::Refused(_) => Sched::Found,
    };
    let facts = Facts {
        first: &first,
        sessions: sessions_of(env, hand)?,
        decision: &decision,
        offered: &offered,
        found: &found,
        scheduler,
        home: home_found.clone().unwrap_or_else(|| PathBuf::from("/")),
        holder: &*holder,
        keyfile: &keyfile,
        keeper: store_program.as_ref().map(|(keeper, _)| keeper.program),
        tables: tables_of(&first, &disk),
        via: (hand.vias)(&first.settings, &*env.var)?,
    };
    let now = gathered(args, &facts, hand, env)?;
    let asked = asked_of(&now, &facts);
    let terminal = env
        .terminal
        .as_deref()
        .ok_or_else(|| Failure::Refused("setup needs a terminal".to_owned()))?;
    let kept_out = hand.kept_out;
    let kept: KeptOut = Arc::new(move |path| kept_out(home_found.as_deref(), path));
    let bound = first.settings.setup.complete_names.value;
    let driven = drive::drive(
        terminal,
        &disk,
        Arc::new(now),
        first.settings.escape.value,
        move |waker| {
            let key: lister::KeyLook = Box::new(move |provider| {
                let slot = Slot {
                    service: service.clone(),
                    account: provider.to_owned(),
                };
                match looker.give_back(&slot) {
                    Held::Key(_) => KeyEnd::Came,
                    Held::Nothing => KeyEnd::Nothing,
                    Held::Unasked(_) => KeyEnd::Unasked,
                }
            });
            Ok(
                Box::new(Lister::start(lister::real(), key, &kept, bound, &waker)?)
                    as Box<dyn Reader>,
            )
        },
    );
    let state = match driven {
        Ok(driven) => driven.state,
        Err(error) => return Err(crate::console::terminal::failure(&error)),
    };
    if state.ended {
        return Ok(Outcome::new(String::new()).with_exit(Exit::Refused));
    }

    let typed = state.key == Some(KeyDone::Entered);
    let slot = plan::account(&state).map(|account| Slot {
        service: first.settings.setup.key_service.value.clone(),
        account: account.word,
    });
    let command = slot.as_ref().and_then(|slot| holder.command(slot));
    let answered = answers::of(&state, &asked, command);
    let keep = || {
        slot.as_ref().map_or_else(
            || Kept::Failed(Trouble::Words("no account was chosen".to_owned())),
            |slot| secret::save(&*holder, slot, &state.typed),
        )
    };
    let verify = |seen: &Settings| -> Result<(), Failure> {
        let none = File::default();
        let source = Source {
            var: &*env.var,
            file: &none,
        };
        let (_, notes) = extras(args, seen, &source)?;
        preflight(seen, env, hand, &decided(&notes), true).map(|_| ())
    };
    let spin = first.settings.spin.value;
    let spinner = if typed {
        let text = texts::spin_key(&plan::place(&state));
        Some(
            terminal
                .spin(spin, crate::console::terminal::Start::Now, &text)
                .map_err(|e| crate::console::terminal::failure(&e))?,
        )
    } else {
        None
    };
    let place = plan::place_of(&state);
    let landing = answers::save_with(
        &answers::Request {
            keep: typed.then_some(answers::Keeping {
                keep: &keep,
                place: &place,
            }),
            now: &asked,
            answers: &answered,
            config: &config,
            read: &read,
            table: hand.table,
            ruled: hand.ruled,
            verify: &verify,
            replace: &bilbo_settings::edit::replace,
            reread: &bilbo_settings::edit::read_regular,
            run: &*env.var,
            unit: &unit_var,
            kinds: hand.kinds,
            groups: hand.providers,
        },
        &mut |_| {},
    );
    let erased = match spinner {
        Some(spinner) => spinner.stop(),
        None => Ok(()),
    };

    let said = plan::after_yes(&state, &landing);
    let view = terminal.view();
    let drawn = |blocks: &[Block]| -> Vec<String> {
        blocks
            .iter()
            .flat_map(|block| draw::safe_block(&view, block).drawn(&view, false))
            .collect()
    };
    let printed = terminal
        .print(&drawn(&said.blocks))
        .map_err(|e| crate::console::terminal::failure(&e));
    if !said.steps {
        return match landing {
            Landing::Stopped {
                why: Stopped::Changed,
                ..
            } => Ok(stopped(texts::changed())),
            Landing::Stopped {
                why: Stopped::Refused(mut refusal),
                key,
                ..
            } => {
                refusal.details = plan::by_hand(&state, &refusal.details, &key);
                Ok(stopped(refusal.message()))
            }
            Landing::Stopped {
                why: Stopped::Failed(failure),
                ..
            } => Err(failure),
            Landing::Written { .. } => erased
                .map_err(|e| crate::console::terminal::failure(&e))
                .and(printed)
                .map(|()| Outcome::new(String::new())),
        };
    }
    printed?;

    let (current, checked) = match &landing {
        Landing::Written {
            saved: Saved::Written { bytes, .. },
            ..
        } => {
            let current = loaded(args, env, hand, bytes, &config, &unit_var)?;
            let checked = preflight(
                &current.settings,
                env,
                hand,
                &decided(&current.notes),
                false,
            )?;
            (current, checked)
        }
        _ => (first, checked),
    };
    erased.map_err(|e| crate::console::terminal::failure(&e))?;
    let spinner = terminal
        .spin(
            spin,
            crate::console::terminal::Start::Now,
            texts::SPIN_NOTES,
        )
        .map_err(|e| crate::console::terminal::failure(&e))?;
    let made = Rc::new(Cell::new(false));
    let ran = {
        let starting = |step: &'static str| {
            if let Some(text) = spoken(step) {
                spinner.say(&text);
            }
        };
        let Loaded {
            settings,
            unit,
            programs,
            plugin,
            ..
        } = current;
        steps_of(
            env,
            hand,
            Gone {
                settings: &settings,
                programs: programs.each_ref(),
                plugin: &plugin,
                checked,
                found,
                unit: Some(unit),
                scheduler: timing,
            },
            &starting,
            Rc::clone(&made),
        )
    };
    let stopped_spin = spinner.stop();
    let Ran {
        report,
        said: notes_said,
    } = ran?;
    stopped_spin.map_err(|e| crate::console::terminal::failure(&e))?;

    let finished: Vec<String> = report
        .lines
        .iter()
        .filter(|row| {
            ["claude", "codex", "agy"].contains(&row.step)
                && matches!(
                    row.status,
                    Status::Installed | Status::Updated | Status::Kept
                )
        })
        .map(|row| name_of(row.step).to_owned())
        .collect();
    let step_failed = report.failed();
    let key_lost = said.exit == Some(1);
    let end = plan::finish(step_failed || key_lost, &finished);
    let mut closing = drawn(&[end]);
    closing.push(String::new());
    terminal
        .print(&closing)
        .map_err(|e| crate::console::terminal::failure(&e))?;

    let keep_made = match &landing {
        Landing::Written {
            made: Made::Typed(keep),
            ..
        } => Some(keep),
        _ => None,
    };
    let person = view::Person {
        notes: if decision.plan == notes::Plan::Skip {
            String::new()
        } else {
            folders::shown(&state.now.home, &notes::canonical_of(&decision.folder))
        },
        notes_made: made.get(),
        notes_followed: matches!(
            &landing,
            Landing::Written {
                saved: Saved::Written {
                    followed: Some(_),
                    ..
                },
                ..
            }
        ),
        refresh: state.now.refresh,
        derive: state.now.derive,
        scheduler: state.now.scheduler.clone(),
        home: state.now.home.clone(),
        model: plan::report_case(&state, keep_made),
        key: plan::key_line(&state, keep_made),
        found: state.found().iter().map(|tool| tool.word).collect(),
    };
    let rows = report.clone();
    let mut outcome = Outcome::new(view::rows(&report, &crate::console::view::View::PLAIN))
        .with_human(move |view| {
            let mut text = view::sentences(&rows, &person, view).join("\n");
            text.push('\n');
            text
        });
    if !notes_said.is_empty() {
        outcome = outcome.with_diagnostics(notes_said);
    }
    if let Some(message) = view::failed(&report, false) {
        outcome = outcome.with_plain_diagnostics(vec![message]);
    }
    if step_failed || key_lost {
        outcome = outcome.with_exit(Exit::Refused);
    }
    Ok(outcome)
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
    use bilbo_setup::secret::Holder;
    use bilbo_setup::timer::Scheduler;

    use bilbo_store::entries::StoreError;
    use bilbo_store::layout::Layout;

    use bilbo_entries::follows::Follow;
    use bilbo_setup::suggest::Listed;

    use super::answers::{Offer, Offered, ToolWay};
    use super::scripted::Scripted;
    use super::{Hand, Keeper, Schedule, Vars, notes, run};
    use crate::console::args::{Parsed, parse, typed};
    use crate::console::env::{Env, Who};
    use crate::console::outcome::Failure;
    use crate::console::settings::{self, Settings};
    use crate::console::terminal::Terminal;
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
                    ..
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

    #[test]
    fn the_timers_row_reads_both_lists() {
        let clause_of = |text: &str| {
            let var: crate::console::env::Var = Rc::new(|name| match name {
                "HOME" => Some(OsString::from("/home/me")),
                _ => None,
            });
            let simulated = |path: &Path| {
                if path == Path::new(CONFIG) {
                    Ok(text.as_bytes().to_vec())
                } else {
                    Err(io::Error::from(io::ErrorKind::NotFound))
                }
            };
            let loaded = settings::load(&*var, &simulated, &kind_keys(), &provider_keys())
                .expect("settings");
            super::clause(&loaded)
        };
        let on = "derive.enabled = true\nllm.provider = \"anthropic\"\n";
        assert_eq!(
            clause_of(on).as_deref(),
            Some("derive.in is empty in the config and the unit")
        );
        assert_eq!(
            clause_of(&format!("{on}derive.all = [\"session\"]\n")),
            None
        );
        assert_eq!(clause_of(&format!("{on}derive.in = [\"garden\"]\n")), None);
    }

    const CONFIG: &str = "/home/me/.config/bilbo/config.toml";
    const CONFIG_TEXT: &str = "setup.notes = \"\"\n";

    #[derive(Clone, Copy)]
    struct Found<'a> {
        only: Option<&'static str>,
        extra: Option<(&'static str, &'static str)>,
        said: &'a Rc<RefCell<Vec<String>>>,
        terminal: Option<&'a Scripted>,
        ports: bool,
    }

    struct Unused;

    impl Scheduler for Unused {
        fn manager(&self) -> bilbo_setup::timer::Manager {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn label(&self, _: &bilbo_setup::timer::Job) -> String {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn files(&self, _: &bilbo_setup::timer::Job) -> Result<bilbo_setup::timer::Files, String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn loaded(
            &self,
            _: &bilbo_setup::timer::Job,
        ) -> Result<bilbo_setup::timer::Loaded, String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn log_path(
            &self,
            _: &bilbo_setup::timer::Job,
        ) -> Result<bilbo_setup::timer::LogPath, String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn log_folder(&self, _: &bilbo_setup::timer::Job) -> Result<bool, String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn make_log_folder(&self, _: &bilbo_setup::timer::Job) -> Result<(), String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn unload(
            &self,
            _: &bilbo_setup::timer::Job,
            _: bilbo_setup::timer::Loaded,
        ) -> Result<(), String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn write(&self, _: &bilbo_setup::timer::Job) -> Result<(), String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn load(&self, _: &bilbo_setup::timer::Job) -> Result<String, String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn left(&self, _: &bilbo_setup::timer::Job) -> Result<bilbo_setup::timer::Left, String> {
            unreachable!("a screen asks the scheduler nothing")
        }

        fn take_out(
            &self,
            _: &bilbo_setup::timer::Job,
            _: &bilbo_setup::timer::Left,
        ) -> Result<Option<String>, String> {
            unreachable!("a screen asks the scheduler nothing")
        }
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
            self.drive_found(
                words,
                agy_off,
                Found {
                    only: None,
                    extra: None,
                    said: &Rc::new(RefCell::new(Vec::new())),
                    terminal: None,
                    ports: false,
                },
            )
        }

        fn drive_found(
            &self,
            words: &[&str],
            agy_off: bool,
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
                terminal: found.terminal.map(|terminal| {
                    std::rc::Rc::new(terminal.clone()) as std::rc::Rc<dyn Terminal>
                }),
                notice: {
                    let said = Rc::clone(found.said);
                    Box::new(move |message| said.borrow_mut().extend(message.plain_lines()))
                },
                ..Env::quiet()
            };
            let person = found.terminal.is_some();
            let find = |value: &OsStr, _: &OsStr| {
                if let Some(terminal) = found.terminal {
                    assert_eq!(
                        terminal.opens(),
                        0,
                        "a program is looked up after the first screen"
                    );
                }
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
                |_: PathBuf, _: PathBuf, _: &Section| -> Box<dyn Scheduler> { Box::new(Unused) };
            let save = |_: &Settings, _: &Path| notes::Answer::Already;
            let table = |_: &Follow| -> String { panic!("no table is written") };
            let apps = |_: &Vars<'_>| -> Vec<Box<dyn Listed>> { Vec::new() };
            let kept_out = |_: Option<&Path>, _: &Path| -> Option<String> { None };
            let derive_kinds = |_: &[String]| Ok(());
            let offers = |_: &Settings, _: &Vars<'_>| -> Result<Offered, Failure> {
                assert!(person, "a run with nobody lists no offer");
                let offers = vec![Offer {
                    provider: "anthropic",
                    way: bilbo_llm::model::Way::Tool,
                    via_key: "llm.anthropic.via",
                    via: "\"tool\"".to_owned(),
                    via_now: false,
                    via_set: false,
                    model: "claude-sonnet-5-5".to_owned(),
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
            let units = || Ok(PathBuf::from("/home/me/Library/LaunchAgents"));
            let hold = |_: PathBuf, _: &Section| -> Box<dyn Holder + Send> {
                panic!("a store that is not found is held")
            };
            let hand = Hand {
                kind: "markdown",
                sessions: "session",
                shell: "/bin/sh",
                save: &save,
                table: &table,
                ruled: &|_, _| None,
                apps: &apps,
                kept_out,
                offers: &offers,
                vias: &vias,
                schedule: found.ports.then_some(Schedule {
                    units: &units,
                    program: "launchctl",
                    missing: bilbo_setup::report::Status::Skipped,
                }),
                kinds: &kinds,
                providers: &providers,
                agent: &agent,
                scheduler: &scheduler,
                find: &find,
                keeper: found.ports.then_some(Keeper {
                    program: "security",
                    hold: &hold,
                }),
                names: &[],
                derive_kinds: &derive_kinds,
                check: &check,
                read: &read,
            };
            run(&setup, &mut env, &loaded, &hand)
        }
    }

    #[test]
    fn a_kind_derive_all_names_wrongly_keeps_its_value_whole() {
        use crate::console::args::Misuse;
        let value = "it's /home/me/x";
        let check = |_: &[String]| -> Result<(), Misuse> {
            Err(Misuse::quoting(
                format!("derive.all: no reader reads the kind '{value}'"),
                &[value],
            ))
        };
        let Err(Failure::Misconfigured(said)) = super::kinds_named(&check, &[]) else {
            panic!("a refusal")
        };
        assert_eq!(said.runs.len(), 1);
        let run = &said.runs[0];
        assert_eq!(&said.text[run.start..run.end], format!("'{value}'"));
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
            terminal: matches!(who, Who::Person)
                .then(|| std::rc::Rc::new(Scripted::new(Vec::new())) as std::rc::Rc<dyn Terminal>),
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
    fn each_program_is_looked_up_once_before_the_first_screen() {
        let keys = |parts: &[char]| {
            Scripted::new(
                parts
                    .iter()
                    .map(|key| {
                        super::scripted::Item::Input(crate::console::terminal::Input::Key(
                            crate::console::keys::Key::Char(*key),
                        ))
                    })
                    .collect(),
            )
        };
        let terminal = keys(&['n', 'n', 'y']);
        let rig = Rig::new(false);
        let done = rig
            .drive_found(
                &["setup", "--ask"],
                true,
                Found {
                    only: None,
                    extra: None,
                    said: &Rc::new(RefCell::new(Vec::new())),
                    terminal: Some(&terminal),
                    ports: true,
                },
            )
            .expect("a run");
        assert_eq!(
            *rig.calls.borrow(),
            ["claude", "codex", "agy", "claude", "launchctl", "security"]
        );
        assert_eq!(terminal.opens(), 1);
        assert_eq!(done.exit_code(), 0);
        assert!(done.stdout(&View::PLAIN).starts_with("notes\tskipped\t"));

        let terminal = Scripted::new(vec![super::scripted::Item::Input(
            crate::console::terminal::Input::Key(crate::console::keys::Key::Char('n')),
        )]);
        let rig = Rig::new(false);
        rig.drive_found(
            &["setup"],
            true,
            Found {
                only: Some("launchctl"),
                extra: Some(("BILBO_SETUP_REFRESH_EVERY", "1m")),
                said: &Rc::new(RefCell::new(Vec::new())),
                terminal: Some(&terminal),
                ports: true,
            },
        )
        .expect("a run");
        let shown: Vec<String> = terminal
            .frames()
            .into_iter()
            .flat_map(|frame| frame.open)
            .collect();
        assert!(
            shown.iter().any(|line| line.contains("every minute")),
            "{shown:#?}"
        );
        assert!(!shown.iter().any(|line| line.contains("10 minutes")));
    }
}
