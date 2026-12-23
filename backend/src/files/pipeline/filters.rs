use super::*;

pub(super) fn grep(input: &str, args: &[String]) -> Result<(String, i32)> {
    let mut invert = false;
    let mut literal = false;
    let mut insensitive = false;
    let mut number = false;
    let mut count = false;
    let (pattern, flags) = args.split_last().ok_or(UNSAFE)?;
    for flag in flags {
        for c in flag.strip_prefix('-').ok_or(UNSAFE)?.chars() {
            match c {
                'i' => insensitive = true,
                'F' => literal = true,
                'n' => number = true,
                'v' => invert = true,
                'c' => count = true,
                'E' => {}
                _ => return Err(UNSAFE),
            }
        }
    }
    let expression = if literal {
        regex::escape(pattern)
    } else {
        pattern.clone()
    };
    let re = regex::RegexBuilder::new(&expression)
        .case_insensitive(insensitive)
        .build()
        .map_err(|_| INVALID)?;
    let mut found = 0;
    let mut out = String::new();
    for (i, line) in input.lines().enumerate() {
        if re.is_match(line) == invert {
            continue;
        }
        found += 1;
        if !count {
            if number {
                out.push_str(&format!("{}:", i + 1))
            }
            out.push_str(line);
            out.push('\n');
        }
    }
    if count {
        out = format!("{found}\n")
    }
    Ok((out, i32::from(found == 0)))
}

pub(super) fn cut(input: &str, args: &[&str]) -> Result<String> {
    let mut delimiter = "\t";
    let mut fields = None;
    let mut suppress = false;
    let mut flags = args.iter().copied();
    while let Some(arg) = flags.next() {
        match arg {
            "-s" => suppress = true,
            "-d" => delimiter = flags.next().ok_or(UNSAFE)?,
            "-f" => fields = flags.next(),
            _ if arg.starts_with("-d") => delimiter = &arg[2..],
            _ if arg.starts_with("-f") => fields = Some(&arg[2..]),
            _ => return Err(UNSAFE),
        }
    }
    if delimiter.chars().count() != 1 {
        return Err(UNSAFE);
    }
    let mut ranges = Vec::new();
    let number = |s: &str| s.parse::<usize>().ok().filter(|n| *n > 0).ok_or(UNSAFE);
    for field in fields.ok_or(UNSAFE)?.split(',') {
        let range = if let Some((a, b)) = field.split_once('-') {
            let start = if a.is_empty() { 1 } else { number(a)? };
            let end = if b.is_empty() { usize::MAX } else { number(b)? };
            start..=end
        } else {
            let n = number(field)?;
            n..=n
        };
        ranges.push(range)
    }
    let mut out = String::new();
    for line in input.lines() {
        if line.contains(delimiter) {
            let values = line
                .split(delimiter)
                .enumerate()
                .filter(|(i, _)| ranges.iter().any(|r| r.contains(&(i + 1))))
                .map(|(_, v)| v)
                .collect::<Vec<_>>();
            out.push_str(&values.join(delimiter))
        } else if suppress {
            continue;
        } else {
            out.push_str(line)
        }
        out.push('\n')
    }
    Ok(out)
}

fn charset(text: &str) -> Result<Vec<char>> {
    let text = match text {
        "[:upper:]" => "A-Z",
        "[:lower:]" => "a-z",
        "[:digit:]" => "0-9",
        _ => text,
    };
    let mut result = vec![];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            result.push(match chars.next().ok_or(UNSAFE)? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                v => v,
            });
        } else if chars.peek() == Some(&'-') {
            chars.next();
            let end = chars.next().ok_or(UNSAFE)?;
            if !end.is_ascii() || end < c {
                return Err(UNSAFE);
            }
            result.extend(c..=end);
        } else {
            result.push(c)
        }
    }
    Ok(result)
}

pub(super) fn translate(input: &str, args: &[&str]) -> Result<String> {
    let (delete, squeeze, from, to) = match args {
        ["-d", from] => (true, false, *from, ""),
        ["-s", from] => (false, true, *from, *from),
        [from, to] => (false, false, *from, *to),
        _ => return Err(UNSAFE),
    };
    let to = charset(to)?;
    let mut table = HashMap::new();
    for (i, c) in charset(from)?.into_iter().enumerate() {
        table.insert(c, to.get(i).or_else(|| to.last()).copied());
    }
    let mut out = String::new();
    for c in input.chars() {
        if let Some(replacement) = table.get(&c) {
            if delete || (squeeze && out.ends_with(c)) {
                continue;
            }
            out.push(replacement.ok_or(UNSAFE)?);
        } else {
            out.push(c)
        }
    }
    Ok(out)
}

pub(super) fn paste(input: &str, args: &[&str]) -> Result<String> {
    let delimiter = match args {
        ["-s"] | ["-s", "-"] => "\t",
        ["-s", "-d", d] | ["-s", "-d", d, "-"] => *d,
        [flag] | [flag, "-"] if flag.starts_with("-sd") => &flag[3..],
        ["-s", flag] | ["-s", flag, "-"] if flag.starts_with("-d") => &flag[2..],
        _ => return Err(UNSAFE),
    };
    if delimiter.chars().count() != 1 {
        return Err(UNSAFE);
    }
    if input.is_empty() {
        return Ok(String::new());
    }
    Ok(input.lines().collect::<Vec<_>>().join(delimiter) + "\n")
}
