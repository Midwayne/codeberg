mod filters;
// Interpret a restricted set of stages in-process. No stage can launch a shell.
use super::*;
use std::time::{Duration, Instant};

const UNSAFE: Error = Error(400, "UNSAFE_PIPE");
const BAD_SED: Error = Error(400, "UNSAFE_SED");
const MAX: usize = 256 * 1024;

fn stages(command: &str) -> Result<Vec<Vec<String>>> {
    if command.len() > 8192 || command.contains(['\n', '\r', '\0', '`']) || command.contains("$(") {
        return Err(UNSAFE);
    }
    let mut out = vec![];
    let mut stage = vec![];
    let mut token = String::new();
    let mut quote = None;
    for ch in command.chars().chain(['|']) {
        if let Some(delim) = quote {
            if ch == delim {
                quote = None
            } else {
                token.push(ch)
            }
        } else if matches!(ch, '\'' | '"') {
            quote = Some(ch)
        } else if ch.is_whitespace() || ch == '|' {
            if !token.is_empty() {
                stage.push(std::mem::take(&mut token))
            }
            if ch == '|' {
                if stage.is_empty() || out.len() >= 16 {
                    return Err(UNSAFE);
                }
                out.push(std::mem::take(&mut stage));
            }
        } else if matches!(ch, ';' | '&' | '>' | '<') {
            return Err(UNSAFE);
        } else {
            token.push(ch)
        }
    }
    if quote.is_some() {
        return Err(UNSAFE);
    }
    Ok(out)
}

fn search(repo: &Repo, args: &[String], deadline: Instant) -> Result<(String, i32)> {
    let mut keys = args.iter().map(String::as_str);
    let (mut list, mut literal, mut numbered, mut ignore_case) = (false, false, false, false);
    let mut pattern = None;
    let mut glob = "**";
    let mut base = repo.root.clone();
    while let Some(arg) = keys.next() {
        match arg {
            "-l" | "--files-with-matches" => list = true,
            "-n" | "--line-number" => numbered = true,
            "-i" | "--ignore-case" => ignore_case = true,
            "-F" | "--fixed-strings" => literal = true,
            "-g" | "--glob" => glob = keys.next().ok_or(UNSAFE)?,
            "-r" | "-R" => {}
            _ if arg.starts_with('-') => return Err(UNSAFE),
            _ if pattern.is_none() => pattern = Some(arg),
            _ => base = resolve(&repo.root, arg)?,
        }
    }
    if glob.starts_with('/') || glob.contains("..") {
        return Err(UNSAFE);
    }
    let filter = globset::Glob::new(glob)
        .map_err(|_| INVALID)?
        .compile_matcher();
    let expr = pattern.ok_or(UNSAFE)?;
    let re = regex::RegexBuilder::new(&if literal {
        regex::escape(expr)
    } else {
        expr.into()
    })
    .case_insensitive(ignore_case)
    .build()
    .map_err(|_| INVALID)?;
    let mut out = String::new();
    for e in walk(&base, &[], None).flatten() {
        if Instant::now() > deadline {
            return Err(Error(504, "TIMEOUT"));
        }
        let rel = e.path().strip_prefix(&repo.root).map_err(|_| FORBIDDEN)?;
        if !filter.is_match(rel) {
            continue;
        }
        let Ok(data) = read(e.path()) else { continue };
        for (i, line) in data.lines().enumerate() {
            if !re.is_match(line) {
                continue;
            }
            out.push_str(&rel.to_string_lossy());
            if list {
                out.push('\n');
                break;
            }
            out.push(':');
            if numbered {
                out.push_str(&format!("{}:", i + 1))
            }
            out.push_str(line);
            out.push('\n');
            if out.len() > MAX {
                break;
            }
        }
        if out.len() > MAX {
            break;
        }
    }
    let code = i32::from(out.is_empty());
    Ok((out, code))
}

fn filter(input: &str, cmd: &str, args: &[String]) -> Result<String> {
    let mut lines: Vec<_> = input.lines().collect();
    let flags: Vec<_> = args.iter().map(String::as_str).collect();
    match (cmd, flags.as_slice()) {
        ("tr", _) => return filters::translate(input, &flags),
        ("cut", _) => return filters::cut(input, &flags),
        ("paste", _) => return filters::paste(input, &flags),
        ("nl", [] | ["-ba"] | ["-b", "a"]) => {
            let mut n = 0;
            return Ok(lines
                .iter()
                .map(|line| {
                    if line.is_empty() && flags.is_empty() {
                        return "       \n".into();
                    }
                    n += 1;
                    format!("{n:6}\t{line}\n")
                })
                .collect());
        }
        ("uniq", ["-c"] | ["-d"] | ["-u"]) => {
            return Ok(lines
                .chunk_by(|a, b| a == b)
                .filter_map(|group| match flags[0] {
                    "-c" => Some(format!("{:7} {}\n", group.len(), group[0])),
                    "-d" if group.len() > 1 => Some(format!("{}\n", group[0])),
                    "-u" if group.len() == 1 => Some(format!("{}\n", group[0])),
                    _ => None,
                })
                .collect())
        }
        ("cat", []) => return Ok(input.into()),
        ("head" | "tail", _) => {
            let n = match flags.as_slice() {
                [] => 10,
                [n] => n
                    .strip_prefix('-')
                    .ok_or(UNSAFE)?
                    .parse()
                    .map_err(|_| UNSAFE)?,
                ["-n", n] => n.parse().map_err(|_| UNSAFE)?,
                _ => return Err(UNSAFE),
            };
            if cmd == "head" {
                lines.truncate(n)
            } else {
                lines = lines.split_off(lines.len().saturating_sub(n))
            }
        }
        ("wc", ["-l"]) => return Ok(format!("{}\n", input.matches('\n').count())),
        ("wc", ["-c"]) => return Ok(format!("{}\n", input.len())),
        ("wc", ["-w"]) => return Ok(format!("{}\n", input.split_whitespace().count())),
        ("sort", [] | ["-u"] | ["-r"]) => {
            lines.sort_unstable();
            if flags == ["-u"] {
                lines.dedup()
            }
            if flags == ["-r"] {
                lines.reverse()
            }
        }
        ("uniq", []) => lines.dedup(),
        ("sed", [script] | ["-n", script]) => return transform(input, script, flags.len() == 2),
        _ => return Err(UNSAFE),
    }
    let mut out = lines.join("\n");
    if !lines.is_empty() {
        out.push('\n')
    }
    Ok(out)
}

pub(super) fn run(repo: &Repo, a: &Value) -> Result<Value> {
    let command = string(a, "command");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut stdout = String::new();
    let mut codes = vec![];
    let mut truncated = false;
    for (i, stage) in stages(command)?.into_iter().enumerate() {
        let (cmd, args) = stage.split_first().ok_or(UNSAFE)?;
        let (mut next, code) = match (i, cmd.as_str()) {
            (0, "rg" | "grep") => search(repo, args, deadline)?,
            (0, "cat") if args.len() == 1 => (read(&resolve(&repo.root, &args[0])?)?, 0),
            (0, _) => return Err(UNSAFE),
            (_, "grep" | "rg") => filters::grep(&stdout, args)?,
            _ => (filter(&stdout, cmd, args)?, 0),
        };
        if next.len() > MAX {
            truncated = true;
            next.truncate(next.floor_char_boundary(MAX));
        }
        codes.push(code);
        stdout = next;
    }
    Ok(json!({"command":command,"stdout":stdout,"exit_codes":codes,"truncated":truncated}))
}

fn transform(input: &str, script: &str, quiet: bool) -> Result<String> {
    if let Some(rest) = script.strip_prefix('/') {
        let (pattern, op) = rest.rsplit_once('/').ok_or(BAD_SED)?;
        if !matches!(op, "p" | "d" | "!p" | "!d") {
            return Err(BAD_SED);
        }
        let regex = regex::Regex::new(pattern).map_err(|_| BAD_SED)?;
        let mut out = String::new();
        for line in input.split_inclusive('\n') {
            let selected = regex.is_match(line.trim_end_matches('\n')) != op.starts_with('!');
            if selected && op.ends_with('d') {
                continue;
            }
            if selected {
                out.push_str(line)
            }
            if !quiet {
                out.push_str(line)
            }
            if out.len() > MAX {
                break;
            }
        }
        return Ok(out);
    }
    let syntax =
        regex::Regex::new(r"^(?:(\d+|\$)(?:,(\d+|\$))?)?([pd]|s/([^/]+)/([^/]*)/(g?))$").unwrap();
    let caps = syntax.captures(script).ok_or(BAD_SED)?;
    let total = input.split_terminator('\n').count();
    let address = |s: &str| {
        if s == "$" {
            Ok(total)
        } else {
            s.parse::<usize>().map_err(|_| BAD_SED)
        }
    };
    let first = caps.get(1).map_or(Ok(1), |m| address(m.as_str()))?;
    let last = caps
        .get(2)
        .map_or(Ok(if caps.get(1).is_some() { first } else { total }), |m| {
            address(m.as_str())
        })?;
    let regex = caps
        .get(4)
        .map(|m| regex::Regex::new(m.as_str()).map_err(|_| BAD_SED))
        .transpose()?;
    let mut out = String::new();
    for (i, line) in input.split_inclusive('\n').enumerate() {
        let selected = (first..=last).contains(&(i + 1));
        if selected && &caps[3] == "d" {
            continue;
        }
        if selected && &caps[3] == "p" {
            out.push_str(line)
        }
        if quiet {
            continue;
        }
        if let Some(re) = regex.as_ref().filter(|_| selected) {
            let text = line.strip_suffix('\n').unwrap_or(line);
            let mut offset = 0;
            for m in re.find_iter(text) {
                out.push_str(&text[offset..m.start()]);
                out.push_str(&caps[5]);
                offset = m.end();
                if out.len() > MAX || &caps[6] != "g" {
                    break;
                }
            }
            out.push_str(&line[offset..]);
        } else {
            out.push_str(line)
        }
        if out.len() > MAX {
            break;
        }
    }
    Ok(out)
}

pub(super) fn sed(input: &str, a: &Value) -> Result<Value> {
    let mut content = transform(input, string(a, "script"), a["quiet"] == true)?;
    let truncated = content.len() > 65536;
    if truncated {
        content.truncate(content.floor_char_boundary(65536))
    }
    Ok(json!({"content":content,"truncated":truncated}))
}
