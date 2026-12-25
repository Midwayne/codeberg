//! Tokenize a restricted command line, preserving empty quoted arguments.

use super::UNSAFE;
use crate::api::Result;
use std::iter::Peekable;
use std::str::Chars;

fn quoted(chars: &mut Peekable<Chars<'_>>, delimiter: char, token: &mut String) -> Result<()> {
    while let Some(ch) = chars.next() {
        if ch == delimiter {
            return Ok(());
        }

        if delimiter == '"' && ch == '\\' && matches!(chars.peek(), Some('"' | '\\')) {
            token.push(chars.next().ok_or(UNSAFE)?);
        } else {
            token.push(ch);
        }
    }

    Err(UNSAFE.with(format!("unterminated {delimiter} quote")))
}

pub(super) fn stages(command: &str) -> Result<Vec<Vec<String>>> {
    if command.len() > 8192 || command.contains(['\n', '\r', '\0']) {
        return Err(UNSAFE.with("command must be one line of at most 8192 bytes"));
    }

    let mut stages = Vec::new();
    let mut stage = Vec::new();
    let mut token = None;
    let mut chars = command.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch.is_whitespace() || ch == '|' {
            if let Some(word) = token.take() {
                stage.push(word);
            }

            if ch == '|' {
                if stage.is_empty() {
                    return Err(UNSAFE.with("empty pipeline stage"));
                }

                if stages.len() >= 15 {
                    return Err(UNSAFE.with("a pipeline has at most 16 stages"));
                }

                stages.push(std::mem::take(&mut stage));
            }

            continue;
        }

        let word = token.get_or_insert_with(String::new);
        match ch {
            '\'' | '"' => quoted(&mut chars, ch, word)?,
            '\\' => word.push(chars.next().ok_or(UNSAFE.with("trailing backslash"))?),
            ';' | '&' | '>' | '<' | '$' | '`' | '{' | '}' | '(' | ')' => {
                return Err(UNSAFE.with(format!("shell operator {ch:?} is not allowed")));
            }
            _ => word.push(ch),
        }
    }

    if let Some(word) = token {
        stage.push(word);
    }

    if stage.is_empty() {
        return Err(UNSAFE.with("empty pipeline stage"));
    }

    stages.push(stage);
    Ok(stages)
}
