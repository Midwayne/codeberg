// Validate the complete program before passing a single -e expression to sed.
// In particular, substitutions can contain separators and blocks can span -e.
use super::BAD_SED;
use crate::api::Result;
use std::str::Chars;

fn delimited(input: &mut Chars<'_>, delimiter: char) -> Result<()> {
    if matches!(delimiter, '\\' | '\n' | '\0') {
        return Err(BAD_SED);
    }

    while let Some(c) = input.next() {
        if c == delimiter {
            return Ok(());
        }
        if c == '\\' {
            input.next().ok_or(BAD_SED)?;
        }
    }
    Err(BAD_SED)
}

pub(super) fn validate(script: &str) -> Result<()> {
    if script.trim().is_empty() || script.contains('\0') || script.len() > 65536 {
        return Err(BAD_SED);
    }

    let mut depth = 0usize;
    let mut input = script.chars();

    while let Some(cmd) = input.next() {
        match cmd {
            c if "0123456789 \t\r\n;$,+~!pPdDnNgGhHxl=qQ".contains(c) => {}
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1).ok_or(BAD_SED)?,
            '#' => {
                input.by_ref().find(|&c| c == '\n');
            }
            ':' | 'b' | 't' | 'T' => {
                while input
                    .as_str()
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || " _-\t".contains(c))
                {
                    input.next();
                }
            }
            '/' => delimited(&mut input, '/')?,
            '\\' => {
                let delim = input.next().ok_or(BAD_SED)?;
                delimited(&mut input, delim)?;
            }
            's' | 'y' => {
                let delim = input.next().ok_or(BAD_SED)?;
                delimited(&mut input, delim)?;
                delimited(&mut input, delim)?;

                while let Some(flag) = input.clone().next() {
                    if ";\n}".contains(flag) {
                        break;
                    }
                    if !" \t".contains(flag)
                        && (cmd != 's' || !("gpIiMm".contains(flag) || flag.is_ascii_digit()))
                    {
                        return Err(BAD_SED);
                    }
                    input.next();
                }
            }
            _ => return Err(BAD_SED),
        }
    }

    if depth != 0 {
        return Err(BAD_SED);
    }

    Ok(())
}

pub(super) fn arguments(script: &str, quiet: bool) -> Result<Vec<String>> {
    validate(script)?;

    let mut args = vec![];
    #[cfg(target_os = "linux")]
    args.push("--sandbox".into());
    if quiet {
        args.push("-n".into());
    }

    args.extend(["-e".into(), script.to_owned()]);
    Ok(args)
}
