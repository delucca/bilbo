use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::keys::Section;
use crate::plugin::{self, Agent};
use crate::report::{Line, Report, Status};
use crate::secret::{Holder, Removal, Slot, Trouble, removal};
use crate::timer::{self, Job, Scheduler};

pub struct Request {
    pub program: Option<PathBuf>,
    pub logs: PathBuf,
    pub variables: Vec<(String, OsString)>,
    pub clause: Option<String>,
    pub section: Section,
}

pub enum Way {
    Off,
    Found {
        agent: Box<dyn Agent>,
        folder: PathBuf,
    },
    Missing {
        value: String,
        default: bool,
    },
}

pub struct Tool {
    pub step: &'static str,
    pub switch: &'static str,
    pub program_key: &'static str,
    pub hooks: Option<&'static str>,
    pub way: Way,
}

pub enum Timing {
    Absent,
    Refused(String),
    Missing {
        program: &'static str,
        status: Status,
    },
    Has(Box<dyn Scheduler>),
}

pub trait Notes {
    fn see_to(&self) -> Line;
}

pub struct Ports<'a> {
    pub notes: Box<dyn Notes + 'a>,
    pub tools: [Tool; 3],
    pub scheduler: Timing,
    pub starting: &'a dyn Fn(&'static str),
    pub plugin: &'a dyn Fn(&'static str) -> Result<PathBuf, String>,
}

fn line(step: &'static str, status: Status, detail: String) -> Line {
    Line {
        step,
        status,
        detail,
    }
}

fn found(tool: &Tool) -> Result<&dyn Agent, Line> {
    let step = tool.step;
    match &tool.way {
        Way::Off => Err(line(
            step,
            Status::Skipped,
            format!("{} is false", tool.switch),
        )),
        Way::Missing { value, default } => Err(if *default {
            line(step, Status::Skipped, format!("{step} is not on PATH"))
        } else if value.contains('/') {
            line(
                step,
                Status::Failed,
                format!(
                    "{}: {value} is not a program this user can run",
                    tool.program_key
                ),
            )
        } else {
            line(
                step,
                Status::Failed,
                format!("{}: {value} is not on PATH", tool.program_key),
            )
        }),
        Way::Found { agent, .. } => Ok(agent.as_ref()),
    }
}

fn tool_lines(tool: &Tool, ports: &Ports<'_>) -> (Line, Option<Line>) {
    let agent = match found(tool) {
        Ok(agent) => agent,
        Err(row) => {
            let hooks = tool
                .hooks
                .map(|hooks| skipped_hooks(tool, hooks, row.status == Status::Failed));
            return (row, hooks);
        }
    };
    (ports.starting)(tool.step);
    let folder = match (ports.plugin)(tool.step) {
        Ok(folder) => folder,
        Err(sentence) => {
            let hooks = tool.hooks.map(|hooks| skipped_hooks(tool, hooks, true));
            return (line(tool.step, Status::Failed, sentence), hooks);
        }
    };
    let row = plugin::step(agent, &folder);
    let hooks = tool.hooks.and_then(|hooks| match row.status {
        Status::Installed | Status::Updated | Status::Kept => {
            (ports.starting)(hooks);
            agent
                .hooks(&folder)
                .map(|mut trusting| plugin::trust(hooks, trusting.hooks.as_mut()))
        }
        _ => Some(skipped_hooks(tool, hooks, true)),
    });
    (row, hooks)
}

fn job(
    request: &Request,
    folders: &[PathBuf],
    step: &'static str,
    verb: &'static str,
    interval: Duration,
    clause: Option<String>,
) -> Job {
    let mut path = folders.to_vec();
    path.extend(
        request
            .section
            .timer_path
            .value
            .split(':')
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from),
    );
    Job {
        step,
        verb,
        interval,
        program: request.program.clone(),
        log: request.logs.join(format!("{verb}.log")),
        variables: request.variables.clone(),
        path,
        clause,
    }
}

pub fn run(request: &Request, ports: &Ports<'_>) -> Report {
    let mut report = Report::default();
    (ports.starting)("notes");
    report.lines.push(ports.notes.see_to());
    let mut folders = Vec::new();
    for tool in &ports.tools {
        let (row, hooks) = tool_lines(tool, ports);
        report.lines.push(row);
        report.lines.extend(hooks);
        if let Way::Found { folder, .. } = &tool.way {
            folders.push(folder.clone());
        }
    }
    let jobs = [
        job(
            request,
            &folders,
            "refresh-timer",
            "refresh",
            request.section.refresh_every.value,
            None,
        ),
        job(
            request,
            &folders,
            "derive-timer",
            "derive",
            request.section.derive_every.value,
            request.clause.clone(),
        ),
    ];
    for job in &jobs {
        let row = match &ports.scheduler {
            Timing::Refused(sentence) => line(job.step, Status::Failed, sentence.clone()),
            Timing::Absent => line(
                job.step,
                Status::Skipped,
                "this platform has neither launchd nor systemd".to_owned(),
            ),
            Timing::Missing { program, status } => {
                line(job.step, *status, format!("{program} is not on PATH"))
            }
            Timing::Has(scheduler) => {
                (ports.starting)(job.step);
                timer::step(scheduler.as_ref(), job)
            }
        };
        report.lines.push(row);
    }
    report
}

pub struct Taken {
    pub holder: Box<dyn Holder>,
    pub slots: Vec<Slot>,
}

pub struct Taking {
    pub tools: [Tool; 3],
    pub scheduler: Timing,
    pub keys: Vec<Taken>,
    pub service: String,
}

fn key_row(taking: &Taking) -> Line {
    let mut order: Vec<&str> = Vec::new();
    for taken in &taking.keys {
        for slot in &taken.slots {
            if !order.contains(&slot.account.as_str()) {
                order.push(&slot.account);
            }
        }
    }
    let mut removed: Vec<&str> = Vec::new();
    let mut failed: Option<Trouble> = None;
    for taken in &taking.keys {
        for slot in &taken.slots {
            match removal(taken.holder.as_ref(), slot) {
                Removal::Absent => {}
                Removal::Removed => {
                    if !removed.contains(&slot.account.as_str()) {
                        removed.push(&slot.account);
                    }
                }
                Removal::Failed(trouble) => {
                    failed.get_or_insert(trouble);
                }
            }
        }
    }
    if let Some(trouble) = failed {
        return line("api-key", Status::Failed, trouble.to_string());
    }
    if removed.is_empty() {
        return line(
            "api-key",
            Status::Absent,
            format!("no key under {}", taking.service),
        );
    }
    order.retain(|account| removed.contains(account));
    line("api-key", Status::Removed, order.join(", "))
}

fn taking_job(step: &'static str, verb: &'static str) -> Job {
    Job {
        step,
        verb,
        interval: Duration::ZERO,
        program: None,
        log: PathBuf::new(),
        variables: Vec::new(),
        path: Vec::new(),
        clause: None,
    }
}

fn skipped_hooks(tool: &Tool, hooks: &'static str, failed: bool) -> Line {
    let step = tool.step;
    line(
        hooks,
        Status::Skipped,
        format!(
            "the {step} step {}",
            if failed { "failed" } else { "was skipped" }
        ),
    )
}

pub fn remove(taking: &Taking) -> Report {
    let mut report = Report::default();
    for tool in &taking.tools {
        let agent = match found(tool) {
            Ok(agent) => agent,
            Err(row) => {
                if let Some(hooks) = tool.hooks {
                    report
                        .lines
                        .push(skipped_hooks(tool, hooks, row.status == Status::Failed));
                }
                report.lines.push(row);
                continue;
            }
        };
        let held = match plugin::glance(agent) {
            Ok(held) => held,
            Err(row) => {
                if let Some(hooks) = tool.hooks {
                    report.lines.push(skipped_hooks(tool, hooks, true));
                }
                report.lines.push(row);
                continue;
            }
        };
        if let Some(hooks) = tool.hooks {
            report.lines.push(match agent.hooks(Path::new("")) {
                Some(mut trusting) => plugin::forget(hooks, trusting.hooks.as_mut()),
                None => skipped_hooks(tool, hooks, false),
            });
        }
        report.lines.push(plugin::removal(agent, &held));
    }
    for (step, verb) in [("refresh-timer", "refresh"), ("derive-timer", "derive")] {
        let job = taking_job(step, verb);
        report.lines.push(match &taking.scheduler {
            Timing::Refused(sentence) => line(step, Status::Failed, sentence.clone()),
            Timing::Absent => line(
                step,
                Status::Skipped,
                "this platform has neither launchd nor systemd".to_owned(),
            ),
            Timing::Missing { program, status } => {
                line(step, *status, format!("{program} is not on PATH"))
            }
            Timing::Has(scheduler) => timer::removal(scheduler.as_ref(), &job),
        });
    }
    report.lines.push(key_row(taking));
    report
}
