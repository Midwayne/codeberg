//! Split one stage into validated flags, expressions and file operands.

use super::options::{self, needs_value, not_allowed, takes_glob, Options};
use super::{sed, UNSAFE};
use crate::api::{Result, FORBIDDEN};
use crate::workspace::{paths, Repo};

#[derive(Default)]
struct Parsed {
    flags: Vec<String>,
    operands: Vec<String>,
    expressions: Vec<String>,
    quiet: bool,
    extended: bool,
    recursive: bool,
}

impl Parsed {
    fn option(&mut self, cmd: &str, key: &str, value: Option<&str>) -> Result<()> {
        if takes_glob(key) {
            let pattern = value
                .ok_or_else(|| needs_value(key))?
                .trim_start_matches('!');
            if pattern.starts_with('/') || pattern.split(['/', '\\']).any(|part| part == "..") {
                return Err(FORBIDDEN.with(format!("{key} {pattern:?} escapes the repository")));
            }
        }

        match key {
            "-e" | "--expression" | "--regexp" => {
                self.expressions
                    .push(value.ok_or_else(|| needs_value(key))?.into());
            }
            "-n" | "--quiet" | "--silent" if cmd == "sed" => self.quiet = true,
            "-E" | "--regexp-extended" if cmd == "sed" => self.extended = true,
            "--recursive" | "--dereference-recursive" if cmd == "grep" => self.recursive = true,
            _ => {
                self.flags.push(key.into());
                self.flags.extend(value.map(str::to_owned));
            }
        }

        Ok(())
    }

    fn collect(cmd: &str, args: &[String]) -> Result<Self> {
        let allowed = options::for_command(cmd)?;
        let mut parsed = Self::default();
        let mut iter = args.iter().map(String::as_str);

        while let Some(arg) = iter.next() {
            if arg == "--" {
                parsed.operands.extend(iter.map(str::to_owned));
                break;
            }

            if arg == "-" || !arg.starts_with('-') {
                parsed.operands.push(arg.into());
                continue;
            }

            if matches!(cmd, "head" | "tail") && arg[1..].bytes().all(|b| b.is_ascii_digit()) {
                parsed.option(cmd, "-n", Some(&arg[1..]))?;
                continue;
            }

            match arg.strip_prefix("--") {
                Some(name) => parsed.long_option(cmd, name, &allowed, &mut iter)?,
                None => parsed.short_options(cmd, &arg[1..], &allowed, &mut iter)?,
            }
        }

        Ok(parsed)
    }

    fn long_option<'a>(
        &mut self,
        cmd: &str,
        arg: &'a str,
        allowed: &Options,
        args: &mut impl Iterator<Item = &'a str>,
    ) -> Result<()> {
        let (name, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(key, value)| (key, Some(value)));
        let key = format!("--{name}");
        let spec = allowed
            .long
            .split_whitespace()
            .find(|spec| spec.trim_end_matches('=') == name)
            .ok_or_else(|| not_allowed(&key, cmd))?;

        let value = match (spec.ends_with('='), inline) {
            (true, value) => Some(
                value
                    .or_else(|| args.next())
                    .ok_or_else(|| needs_value(&key))?,
            ),
            (false, Some(_)) => return Err(UNSAFE.with(format!("flag {key:?} takes no value"))),
            (false, None) => None,
        };

        self.option(cmd, &key, value)
    }

    fn short_options<'a>(
        &mut self,
        cmd: &str,
        arg: &'a str,
        allowed: &Options,
        args: &mut impl Iterator<Item = &'a str>,
    ) -> Result<()> {
        let mut letters = arg.chars();

        while let Some(letter) = letters.next() {
            if cmd == "grep" && matches!(letter, 'r' | 'R') {
                self.recursive = true;
                continue;
            }

            let key = format!("-{letter}");

            if allowed.values.contains(letter) {
                let value = match letters.as_str() {
                    "" => args.next().ok_or_else(|| needs_value(&key))?,
                    rest => rest,
                };

                return self.option(cmd, &key, Some(value));
            }

            if !allowed.switches.contains(letter) {
                return Err(not_allowed(&key, cmd));
            }

            self.option(cmd, &key, None)?;
        }

        Ok(())
    }

    /// Turn expressions into flags. The flags end with `--`, so operands that
    /// follow can never be read as options.
    fn finish(mut self, cmd: &str, first: bool) -> Result<(Vec<String>, Vec<String>)> {
        let files = self.flags.iter().any(|flag| flag == "--files");

        if matches!(cmd, "rg" | "grep" | "sed") && self.expressions.is_empty() && !files {
            if self.operands.is_empty() {
                return Err(UNSAFE.with(format!("{cmd} requires a pattern")));
            }

            self.expressions.push(self.operands.remove(0));
        }

        match cmd {
            "sed" => {
                let mut flags = sed::arguments(&self.expressions.join("\n"), self.quiet)?;
                if self.extended {
                    flags.insert(0, "-E".into());
                }
                self.flags = flags;
            }
            "tr" if !(1..=2).contains(&self.operands.len()) => {
                return Err(UNSAFE.with("tr takes one or two character sets"));
            }
            "tr" => {
                self.flags.push("--".into());
                self.flags.append(&mut self.operands);
                return Ok((self.flags, Vec::new()));
            }
            "rg" | "grep" => {
                if !first && (files || self.recursive) {
                    return Err(UNSAFE.with("recursive search is only allowed in the first stage"));
                }

                if self.recursive {
                    self.flags.push("-r".into());
                }

                for expression in self.expressions.drain(..) {
                    self.flags.extend(["-e".into(), expression]);
                }
            }
            // A second uniq operand names an output file.
            "uniq" if self.operands.len() > 1 => {
                return Err(UNSAFE.with("uniq accepts at most one input file"));
            }
            _ => {}
        }

        self.flags.push("--".into());
        Ok((self.flags, self.operands))
    }
}

/// Validate one stage. File operands must exist inside the repository and are
/// only accepted in the first stage, where no input is piped in.
pub(super) fn parse(repo: &Repo, cmd: &str, args: &[String], first: bool) -> Result<Vec<String>> {
    let (mut flags, operands) = Parsed::collect(cmd, args)?.finish(cmd, first)?;

    for operand in operands {
        if operand == "-" {
            flags.push(operand);
            continue;
        }

        if !first {
            return Err(UNSAFE.with("file operands are only allowed in the first stage"));
        }

        // Pass the normalized path: a symlinked `dir/..` must not change its meaning.
        paths::existing(&repo.root, &operand)?;
        let path = paths::relative(&operand)?;
        flags.push(if path.as_os_str().is_empty() {
            ".".into()
        } else {
            path.to_string_lossy().into_owned()
        });
    }

    Ok(flags)
}
