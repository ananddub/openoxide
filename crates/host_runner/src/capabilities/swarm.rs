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
                "--update-order",
                "--update-failure-action",
                "--rollback-order",
                "--rollback-parallelism",
                "--rollback-delay",
                "--network-add",
                "--network-rm",
                "--constraint-add",
                "--constraint-rm",
                "--limit-cpu",
                "--reserve-cpu",
                "--reserve-memory",
                "--health-interval",
                "--health-timeout",
                "--health-retries",
                "--health-start-period",
            ],
            &["--force", "--with-registry-auth", "--detach", "-d", "--quiet", "-q"],
            ONE,
        ),
        "rollback" => rule(&[], &["--detach", "-d", "--quiet", "-q"], ONE),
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
    let (flags, names) = parse(&format!("service {action}"), &rule, rest)?;
    for (flag, value) in flags {
        if !service_flag_value_ok(flag, value) {
            return Err(denied(format!(
                "docker service {action} `{flag}` does not accept `{value}`"
            )));
        }
    }
    check_names(action, &names, |name| {
        if action != "scale" {
            return is_name(name);
        }
        name.split_once('=')
            .is_some_and(|(service, replicas)| is_name(service) && replicas.parse::<u32>().is_ok())
    })
}

/// Values of the flags that name something: only the shapes the panel sends. Networks other than
/// overlay names (`host`, `none`, ...) stay out because they would reach the node's own stack.
fn service_flag_value_ok(flag: &str, value: &str) -> bool {
    let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    let duration = |v: &str| {
        !v.is_empty()
            && v.starts_with(|c: char| c.is_ascii_digit())
            && v.chars().all(|c| c.is_ascii_digit() || c == '.' || "nsumh".contains(c))
    };
    match flag {
        "--update-order" | "--rollback-order" => ["stop-first", "start-first"].contains(&value),
        "--update-failure-action" => ["pause", "continue", "rollback"].contains(&value),
        "--rollback-parallelism" | "--health-retries" => digits(value),
        "--rollback-delay" | "--health-interval" | "--health-timeout" | "--health-start-period" => duration(value),
        "--limit-cpu" | "--reserve-cpu" => {
            !value.is_empty() && value.chars().all(|c| c.is_ascii_digit() || c == '.') && value != "."
        }
        "--reserve-memory" => {
            value.starts_with(|c: char| c.is_ascii_digit())
                && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        }
        "--network-add" | "--network-rm" => is_name(value) && !["host", "none", "bridge", "ingress"].contains(&value),
        "--constraint-add" | "--constraint-rm" => is_constraint(value),
        _ => true,
    }
}

fn is_constraint(value: &str) -> bool {
    let Some((key, operand)) = value.split_once("==").or_else(|| value.split_once("!=")) else {
        return false;
    };
    (key.starts_with("node.") || key.starts_with("engine."))
        && key.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        && !operand.is_empty()
        && operand
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/:".contains(c))
}

/// `args` follow `docker swarm`. The panel bootstraps its own host, joins it to a manager it was
/// given a token for, and leaves; forcing a new cluster or changing cluster settings stays out.
pub(super) fn swarm_args(args: &[String]) -> Result<(), ExecError> {
    let (action, rest) = action("swarm", args)?;
    let rule = match action {
        "init" => rule(&["--advertise-addr", "--listen-addr"], &[], NONE),
        "join" => rule(&["--token", "--advertise-addr", "--listen-addr"], &[], ONE),
        "leave" => rule(&[], &["--force", "-f"], NONE),
        "join-token" => rule(&[], &["--quiet", "-q", "--rotate"], ONE),
        _ => return Err(denied(format!("docker swarm `{action}` is not allow-listed"))),
    };
    let (flags, names) = parse(&format!("swarm {action}"), &rule, rest)?;
    for (flag, value) in flags {
        let valid = match flag {
            "--token" => is_join_token(value),
            _ => is_address(value),
        };
        if !valid {
            return Err(denied(format!(
                "docker swarm {action} `{flag}` does not accept `{value}`"
            )));
        }
    }
    check_names(action, &names, |name| match action {
        "join-token" => ["worker", "manager"].contains(&name),
        "join" => is_address(name),
        _ => true,
    })
}

fn is_join_token(token: &str) -> bool {
    token
        .strip_prefix("SWMTKN-1-")
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

/// A host or IP with an optional port, IPv6 in brackets; never anything a shell or flag parser reads.
fn is_address(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '[')
        && value.chars().all(|c| c.is_ascii_alphanumeric() || ".:-[]_".contains(c))
}

/// `args` follow `docker node`.
pub(super) fn node_args(args: &[String]) -> Result<(), ExecError> {
    let (action, rest) = action("node", args)?;
    let rule = match action {
        "ls" => rule(LIST_VALUES, &["--quiet", "-q"], NONE),
        "inspect" => rule(&["--format", "-f"], &["--pretty"], SOME),
        "update" => rule(&["--role", "--availability", "--label-add", "--label-rm"], &[], ONE),
        "rm" => rule(&[], &["--force", "-f"], SOME),
        _ => return Err(denied(format!("docker node `{action}` is not allow-listed"))),
    };
    let (flags, names) = parse(&format!("node {action}"), &rule, rest)?;
    check_names(action, &names, is_name)?;
    for (flag, value) in flags {
        let allowed: &[&str] = match flag {
            "--role" => &["worker", "manager"],
            "--availability" => &["active", "pause", "drain"],
            _ => continue,
        };
        if !allowed.contains(&value) {
            return Err(denied(format!("docker node update `{flag}` does not accept `{value}`")));
        }
    }
    Ok(())
}

/// `args` follow `docker secret` or `docker config`: create from stdin (`-`) or a file under the
/// allowed roots, list and remove by name. Drivers and templating stay out.
pub(super) fn payload_args(policy: &Policy, kind: &str, args: &[String]) -> Result<(), ExecError> {
    let (action, rest) = action(kind, args)?;
    let rule = match action {
        "create" => rule(&["--label", "-l"], &[], (2, 2)),
        "ls" => rule(LIST_VALUES, LIST_SWITCHES, NONE),
        "rm" => rule(&[], &[], SOME),
        _ => return Err(denied(format!("docker {kind} `{action}` is not allow-listed"))),
    };
    let (flags, names) = parse(&format!("{kind} {action}"), &rule, rest)?;
    for (flag, value) in flags {
        if ["--label", "-l"].contains(&flag) && !is_label(value) {
            return Err(denied(format!(
                "docker {kind} create `{flag}` does not accept `{value}`"
            )));
        }
    }
    if action != "create" {
        return check_names(action, &names, is_name);
    }
    check_names(action, &names[..1], is_name)?;
    let source = names[1];
    if source == "-" || is_inside(Path::new(source), &policy.fs_roots) {
        return Ok(());
    }
    Err(denied(format!(
        "docker {kind} source `{source}` must be `-` or inside the allowed roots"
    )))
}

fn is_label(value: &str) -> bool {
    value
        .split_once('=')
        .is_some_and(|(key, val)| is_name(key) && val.chars().all(|c| c.is_ascii_alphanumeric() || "_.-/:".contains(c)))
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
        if arg == "-" || !arg.starts_with('-') {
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
