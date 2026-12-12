//! Argument rules for `docker stack` and `docker service`: each action takes only the flags the
//! panel sends, so nothing here can add mounts, capabilities or networks to a running service.

use super::exec::{ExecError, Policy, is_inside};
use std::path::Path;

/// The flags one action accepts and how many names follow them.
struct Rule {
    values: &'static [&'static str],
    switches: &'static [&'static str],
    names: (usize, usize),
}

const ONE: (usize, usize) = (1, 1);
const SOME: (usize, usize) = (1, usize::MAX);
const NONE: (usize, usize) = (0, 0);
const LIST_VALUES: &[&str] = &["--filter", "-f", "--format"];
const LIST_SWITCHES: &[&str] = &["--quiet", "-q", "--no-trunc"];

const fn rule(values: &'static [&'static str], switches: &'static [&'static str], names: (usize, usize)) -> Rule {
    Rule {
        values,
        switches,
        names,
    }
}

/// `args` follow `docker stack`.
pub(super) fn stack_args(policy: &Policy, args: &[String]) -> Result<(), ExecError> {
    let (action, rest) = action("stack", args)?;
    let rule = match action {
        "deploy" => rule(
            &["--compose-file", "-c", "--resolve-image"],
            &["--prune", "--with-registry-auth", "--detach", "-d", "--quiet", "-q"],
            ONE,
        ),
        "rm" => rule(&[], &["--detach", "-d"], SOME),
        "services" => rule(LIST_VALUES, LIST_SWITCHES, ONE),
        "ps" => rule(LIST_VALUES, LIST_SWITCHES, ONE),
        "ls" => rule(&["--format"], &[], NONE),
        _ => return Err(denied(format!("docker stack `{action}` is not allow-listed"))),
    };
    let (flags, names) = parse(&format!("stack {action}"), &rule, rest)?;
    check_names(action, &names, is_name)?;
    if action != "deploy" {
        return Ok(());
    }
    let mut files = flags
        .iter()
        .filter(|(flag, _)| ["--compose-file", "-c"].contains(flag))
        .map(|(_, path)| *path)
        .peekable();
    if files.peek().is_none() {
        return Err(denied("docker stack deploy needs --compose-file".into()));
    }
    match files.find(|path| !is_inside(Path::new(path), &policy.fs_roots)) {
        Some(path) => Err(denied(format!("compose file `{path}` is outside the allowed roots"))),
        None => Ok(()),
    }
}

/// `args` follow `docker service`.
pub(super) fn service_args(args: &[String]) -> Result<(), ExecError> {
    let (action, rest) = action("service", args)?;
    let rule = match action {
        "ls" => rule(LIST_VALUES, &["--quiet", "-q"], NONE),
        "ps" => rule(LIST_VALUES, LIST_SWITCHES, SOME),
        "inspect" => rule(&["--format", "-f"], &["--pretty"], SOME),
        "update" => rule(
            &[
                "--image",
                "--replicas",
                "--label-add",
                "--label-rm",
                "--env-add",
                "--env-rm",
                "--limit-memory",
                "--update-parallelism",
                "--update-delay",
            ],
            &["--force", "--with-registry-auth", "--detach", "-d", "--quiet", "-q"],
            ONE,
        ),
        "scale" => rule(&[], &["--detach", "-d"], SOME),
        "logs" => rule(
            &["--tail", "-n", "--since"],
            &[
                "--follow",
                "-f",
                "--timestamps",
                "-t",
                "--raw",
                "--no-task-ids",
                "--no-trunc",
            ],
            ONE,
        ),
        "rm" => rule(&[], &[], SOME),
        _ => return Err(denied(format!("docker service `{action}` is not allow-listed"))),
    };
    let (_, names) = parse(&format!("service {action}"), &rule, rest)?;
    check_names(action, &names, |name| {
        if action != "scale" {
            return is_name(name);
        }
        name.split_once('=')
            .is_some_and(|(service, replicas)| is_name(service) && replicas.parse::<u32>().is_ok())
    })
}

fn denied(message: String) -> ExecError {
    ExecError::Denied(message)
}

fn action<'a>(command: &str, args: &'a [String]) -> Result<(&'a str, &'a [String]), ExecError> {
    args.split_first()
        .map(|(action, rest)| (action.as_str(), rest))
        .ok_or_else(|| denied(format!("docker {command} needs an action")))
}

fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

fn check_names(action: &str, names: &[&str], valid: impl Fn(&str) -> bool) -> Result<(), ExecError> {
    match names.iter().find(|name| !valid(name)) {
        Some(name) => Err(denied(format!("docker `{action}` does not accept `{name}`"))),
        None => Ok(()),
    }
}

/// Splits `args` into `(flag, value)` pairs and names, refusing any flag the rule does not list.
#[allow(clippy::type_complexity)]
fn parse<'a>(
    command: &str,
    rule: &Rule,
    args: &'a [String],
) -> Result<(Vec<(&'a str, &'a str)>, Vec<&'a str>), ExecError> {
    let (mut flags, mut names) = (Vec::new(), Vec::new());
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if !arg.starts_with('-') {
            names.push(arg);
            continue;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (arg, None),
        };
        if rule.switches.contains(&flag) && matches!(inline, None | Some("true" | "false")) {
            continue;
        }
        if !rule.values.contains(&flag) {
            return Err(denied(format!("docker {command} flag `{arg}` is not allowed")));
        }
        let value = inline
            .or_else(|| rest.next())
            .ok_or_else(|| denied(format!("docker {command} flag `{flag}` needs a value")))?;
        flags.push((flag, value));
    }
    let (min, max) = rule.names;
    if names.len() < min || names.len() > max {
        return Err(denied(format!("docker {command} got {} names", names.len())));
    }
    Ok((flags, names))
}
