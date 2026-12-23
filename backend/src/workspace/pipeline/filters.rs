use super::{sed, UNSAFE};
use crate::api::{Result, FORBIDDEN, INVALID};
use crate::workspace::{read, resolve, Repo};

// Each entry lists switches, short options taking values and exact long names.
// A trailing '=' requires a value. Never pass long-option abbreviations through.
fn options(cmd: &str) -> Result<(&'static str, &'static str, &'static str)> {
    Ok(match cmd {
        "sort" => (
            "bdfghinMrRsucCmVz",
            "ktS",
            "ignore-leading-blanks dictionary-order ignore-case general-numeric-sort \
             human-numeric-sort ignore-nonprinting month-sort numeric-sort reverse version-sort \
             stable unique zero-terminated check merge random-sort debug key= field-separator= \
             buffer-size= parallel= sort= batch-size=",
        ),
        "rg" => (
            "abcFHiIlnNoqSsUuvVwx",
            "ABCeEgmMrtT",
            "files files-with-matches files-without-match count count-matches fixed-strings \
             ignore-case case-sensitive smart-case line-number no-line-number only-matching \
             invert-match word-regexp line-regexp hidden no-ignore no-heading heading \
             with-filename no-filename multiline multiline-dotall text quiet stats trim json glob= \
             iglob= type= type-not= regexp= replace= context= before-context= after-context= \
             max-count= max-depth= max-columns= sort= sortr= color= encoding=",
        ),
        "grep" => (
            "abcEFGhiHIlLnoqsvwxZ",
            "ABCem",
            "files-with-matches files-without-match count fixed-strings extended-regexp \
             basic-regexp ignore-case line-number only-matching invert-match word-regexp \
             line-regexp with-filename no-filename text quiet regexp= context= before-context= \
             after-context= max-count=",
        ),
        "head" | "tail" => (
            "qvz",
            "nc",
            "lines= bytes= quiet silent verbose zero-terminated",
        ),
        "uniq" => (
            "cdDiuz",
            "fsw",
            "count repeated ignore-case unique zero-terminated skip-fields= skip-chars= \
             check-chars=",
        ),
        "cut" => (
            "nsz",
            "bcdf",
            "bytes= characters= delimiter= fields= complement only-delimited output-delimiter= \
             zero-terminated",
        ),
        "wc" => ("clmwL", "", "bytes chars lines max-line-length words"),
        "cat" => (
            "AbEenstTuv",
            "",
            "number number-nonblank squeeze-blank show-all show-ends show-tabs show-nonprinting",
        ),
        "nl" => (
            "p",
            "bdfhilnsvw",
            "body-numbering= section-delimiter= footer-numbering= header-numbering= \
             line-increment= join-blank-lines= number-format= no-renumber number-separator= \
             starting-line-number= number-width=",
        ),
        "paste" => ("sz", "d", "serial delimiters= zero-terminated"),
        "tr" => (
            "cCdst",
            "",
            "complement delete squeeze-repeats truncate-set1",
        ),
        "sed" => ("n", "e", "quiet silent expression="),
        _ => return Err(UNSAFE),
    })
}

#[derive(Default)]
struct Parsed {
    flags: Vec<String>,
    operands: Vec<String>,
    expressions: Vec<String>,
    quiet: bool,
    recursive: bool,
}

impl Parsed {
    fn option(&mut self, key: &str, value: Option<&str>) -> Result<()> {
        if matches!(key, "-g" | "--glob" | "--iglob") {
            let pattern = value.ok_or(UNSAFE)?.trim_start_matches('!');
            if pattern.starts_with('/') || pattern.split(['/', '\\']).any(|part| part == "..") {
                return Err(FORBIDDEN);
            }
        }

        match key {
            "-e" | "--expression" | "--regexp" => {
                self.expressions.push(value.ok_or(UNSAFE)?.into())
            }
            "-n" | "--quiet" | "--silent" if value.is_none() => {
                self.quiet = true;
                self.flags.push(key.into());
            }
            _ => {
                self.flags.push(key.into());
                if let Some(value) = value {
                    self.flags.push(value.into())
                }
            }
        }
        Ok(())
    }

    fn collect(cmd: &str, args: &[String]) -> Result<Self> {
        let (switches, values, long) = options(cmd)?;
        let mut p = Self::default();
        let mut iter = args.iter().map(String::as_str);
        while let Some(arg) = iter.next() {
            if arg == "--" {
                p.operands.extend(iter.map(str::to_owned));
                break;
            }
            if arg == "-" || !arg.starts_with('-') {
                p.operands.push(arg.into());
                continue;
            }
            if matches!(cmd, "head" | "tail") && arg[1..].bytes().all(|b| b.is_ascii_digit()) {
                p.option("-n", Some(&arg[1..]))?;
                continue;
            }
            if let Some(name) = arg.strip_prefix("--") {
                let (name, inline) = name
                    .split_once('=')
                    .map_or((name, None), |(k, v)| (k, Some(v)));
                let spec = long
                    .split_whitespace()
                    .find(|s| s.trim_end_matches('=') == name)
                    .ok_or(UNSAFE)?;
                let value = if spec.ends_with('=') {
                    Some(inline.or_else(|| iter.next()).ok_or(UNSAFE)?)
                } else if inline.is_some() {
                    return Err(UNSAFE);
                } else {
                    None
                };
                p.option(&format!("--{name}"), value)?;
                continue;
            }
            let mut letters = arg[1..].chars();
            while let Some(c) = letters.next() {
                if cmd == "grep" && matches!(c, 'r' | 'R') {
                    p.recursive = true;
                    continue;
                }
                let key = format!("-{c}");
                if values.contains(c) {
                    let v = if letters.as_str().is_empty() {
                        iter.next().ok_or(UNSAFE)?
                    } else {
                        letters.as_str()
                    };
                    p.option(&key, Some(v))?;
                    break;
                }
                if !switches.contains(c) {
                    return Err(UNSAFE);
                }
                p.option(&key, None)?;
            }
        }
        Ok(p)
    }
}

pub(super) fn parse(
    repo: &Repo,
    cmd: &str,
    args: &[String],
    first: bool,
    input: &mut Vec<u8>,
) -> Result<Vec<String>> {
    let mut p = Parsed::collect(cmd, args)?;
    let search = matches!(cmd, "rg" | "grep");
    let files = p.flags.iter().any(|a| a == "--files");
    if (search || cmd == "sed") && p.expressions.is_empty() && !files {
        if p.operands.is_empty() {
            return Err(UNSAFE);
        }
        p.expressions.push(p.operands.remove(0));
    }
    if cmd == "sed" {
        p.flags = sed::arguments(&p.expressions.join("\n"), p.quiet)?;
    }
    if cmd == "tr" {
        if !(1..=2).contains(&p.operands.len()) {
            return Err(UNSAFE);
        }
        p.flags.push("--".into());
        p.flags.extend(p.operands);
        return Ok(p.flags);
    }
    if search {
        if !first && (files || p.recursive) {
            return Err(UNSAFE);
        }
        if p.recursive {
            p.flags.push("-r".into())
        }
        for expr in p.expressions {
            p.flags.extend(["-e".into(), expr]);
        }
        p.flags.push("--".into());
    }

    for operand in p.operands {
        if operand == "-" {
            if cmd == "paste" {
                p.flags.push(operand);
            }
            continue;
        }
        if !first {
            return Err(UNSAFE);
        }

        let path = resolve(&repo.root, &operand)?;
        if search {
            if !path.is_file() && !path.is_dir() {
                return Err(UNSAFE);
            }
            p.flags.push(operand)
        } else {
            let data = read(&path)?;
            if input.len() + data.len() > 4 * 1024 * 1024 {
                return Err(INVALID);
            }
            input.extend_from_slice(data.as_bytes());
        }
    }
    Ok(p.flags)
}
