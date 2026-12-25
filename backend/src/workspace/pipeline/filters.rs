use super::{
    options::{self, Options},
    sed, UNSAFE,
};
use crate::api::{Result, FORBIDDEN, INVALID};
use crate::workspace::{read, resolve, Repo};

#[derive(Default)]
struct Parsed {
    flags: Vec<String>,
    operands: Vec<String>,
    expressions: Vec<String>,
    quiet: bool,
    recursive: bool,
}

impl Parsed {
    fn prepare(&mut self, cmd: &str, first: bool) -> Result<()> {
        let files = self.flags.iter().any(|flag| flag == "--files");

        if matches!(cmd, "rg" | "grep" | "sed") && self.expressions.is_empty() && !files {
            if self.operands.is_empty() {
                return Err(UNSAFE);
            }

            self.expressions.push(self.operands.remove(0));
        }

        match cmd {
            "sed" => self.flags = sed::arguments(&self.expressions.join("\n"), self.quiet)?,
            "tr" => {
                if !(1..=2).contains(&self.operands.len()) {
                    return Err(UNSAFE);
                }

                self.flags.push("--".into());
                self.flags.append(&mut self.operands);
            }
            "rg" | "grep" => {
                if !first && (files || self.recursive) {
                    return Err(UNSAFE);
                }

                if self.recursive {
                    self.flags.push("-r".into());
                }

                for expression in self.expressions.drain(..) {
                    self.flags.extend(["-e".into(), expression]);
                }

                self.flags.push("--".into());
            }
            _ => {}
        }

        Ok(())
    }

    fn option(&mut self, key: &str, value: Option<&str>) -> Result<()> {
        if matches!(key, "-g" | "--glob" | "--iglob") {
            let pattern = value.ok_or(UNSAFE)?.trim_start_matches('!');
            if pattern.starts_with('/') || pattern.split(['/', '\\']).any(|part| part == "..") {
                return Err(FORBIDDEN);
            }
        }

        match key {
            "-e" | "--expression" | "--regexp" => {
                self.expressions.push(value.ok_or(UNSAFE)?.into());
            }
            "-n" | "--quiet" | "--silent" if value.is_none() => {
                self.quiet = true;
                self.flags.push(key.into());
            }
            _ => {
                self.flags.push(key.into());
                if let Some(value) = value {
                    self.flags.push(value.into());
                }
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
                parsed.option("-n", Some(&arg[1..]))?;
                continue;
            }

            if let Some(name) = arg.strip_prefix("--") {
                parsed.long_option(name, &allowed, &mut iter)?;
            } else {
                parsed.short_options(cmd, &arg[1..], &allowed, &mut iter)?;
            }
        }

        Ok(parsed)
    }

    fn long_option<'a>(
        &mut self,
        arg: &'a str,
        allowed: &Options,
        args: &mut impl Iterator<Item = &'a str>,
    ) -> Result<()> {
        let (name, inline) = arg
            .split_once('=')
            .map_or((arg, None), |(key, value)| (key, Some(value)));
        let spec = allowed
            .long
            .split_whitespace()
            .find(|spec| spec.trim_end_matches('=') == name)
            .ok_or(UNSAFE)?;

        let value = match (spec.ends_with('='), inline) {
            (true, value) => Some(value.or_else(|| args.next()).ok_or(UNSAFE)?),
            (false, Some(_)) => return Err(UNSAFE),
            (false, None) => None,
        };

        self.option(&format!("--{name}"), value)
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
                    "" => args.next().ok_or(UNSAFE)?,
                    rest => rest,
                };

                return self.option(&key, Some(value));
            }

            if !allowed.switches.contains(letter) {
                return Err(UNSAFE);
            }

            self.option(&key, None)?;
        }

        Ok(())
    }
}

pub(super) fn parse(
    repo: &Repo,
    cmd: &str,
    args: &[String],
    first: bool,
    input: &mut Vec<u8>,
) -> Result<Vec<String>> {
    let mut parsed = Parsed::collect(cmd, args)?;
    parsed.prepare(cmd, first)?;

    let Parsed {
        mut flags,
        operands,
        ..
    } = parsed;

    for operand in operands {
        if operand == "-" {
            if cmd == "paste" {
                flags.push(operand);
            }

            continue;
        }

        if !first {
            return Err(UNSAFE);
        }

        let path = resolve(&repo.root, &operand)?;

        if matches!(cmd, "rg" | "grep") {
            if !path.is_file() && !path.is_dir() {
                return Err(UNSAFE);
            }

            flags.push(operand);
        } else {
            append_file(input, &path)?;
        }
    }

    Ok(flags)
}

fn append_file(input: &mut Vec<u8>, path: &std::path::Path) -> Result<()> {
    let data = read(path)?;

    if input.len() + data.len() > crate::workspace::files::MAX_FILE_BYTES {
        return Err(INVALID);
    }

    input.extend_from_slice(data.as_bytes());
    Ok(())
}
