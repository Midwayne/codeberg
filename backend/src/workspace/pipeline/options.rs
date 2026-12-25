use super::UNSAFE;
use crate::api::Result;

pub(super) struct Options {
    pub switches: &'static str,
    pub values: &'static str,
    pub long: &'static str,
}

const COMMANDS: &str = "rg, grep, head, tail, wc, sort, uniq, cut, tr, nl, cat, paste or sed";

// Each entry lists switches, short options taking values and exact long names.
// A trailing '=' requires a value. Never pass long-option abbreviations through.
// Options that follow symlinks, run programs, read pattern files or write
// output files are deliberately absent.
pub(super) fn for_command(cmd: &str) -> Result<Options> {
    let (switches, values, long) = match cmd {
        "sort" => (
            "bdfghinMrRsucCmVz",
            "ktS",
            "ignore-leading-blanks dictionary-order ignore-case general-numeric-sort \
             human-numeric-sort ignore-nonprinting month-sort numeric-sort reverse version-sort \
             stable unique zero-terminated check merge random-sort debug key= field-separator= \
             buffer-size= parallel= sort= batch-size=",
        ),
        "rg" => (
            "abcFHiIlnNoqSsUuvVwxP0",
            "ABCeEgjmMrtT",
            "files files-with-matches files-without-match count count-matches fixed-strings \
             ignore-case case-sensitive smart-case line-number no-line-number only-matching \
             invert-match word-regexp line-regexp hidden no-hidden no-ignore no-ignore-vcs \
             no-ignore-parent no-ignore-dot no-ignore-global no-ignore-exclude unrestricted \
             no-heading heading with-filename no-filename multiline multiline-dotall text binary \
             no-binary quiet stats json vimgrep column no-column byte-offset pcre2 no-pcre2 \
             null null-data no-messages passthru trim pretty crlf include-zero sort-files \
             line-buffered block-buffered max-columns-preview glob-case-insensitive \
             one-file-system no-unicode type-list glob= iglob= type= type-not= regexp= \
             replace= context= before-context= after-context= max-count= max-depth= \
             max-columns= max-filesize= sort= sortr= color= colors= encoding= engine= \
             threads= context-separator= field-match-separator= field-context-separator= \
             path-separator=",
        ),
        "grep" => (
            "abcEFGhiHIlLnoqsvwxyzZPTU",
            "ABCemd",
            "files-with-matches files-without-match count fixed-strings extended-regexp \
             basic-regexp perl-regexp ignore-case no-ignore-case line-number only-matching \
             invert-match word-regexp line-regexp with-filename no-filename text quiet silent \
             no-messages null null-data initial-tab byte-offset line-buffered recursive \
             dereference-recursive regexp= context= before-context= after-context= max-count= \
             include= exclude= exclude-dir= binary-files= directories= label= color= colour=",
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
        "sed" => ("nE", "e", "quiet silent regexp-extended expression="),
        _ => return Err(UNSAFE.with(format!("command {cmd:?} is not allowed; use {COMMANDS}"))),
    };

    Ok(Options {
        switches,
        values,
        long,
    })
}

/// Options whose value is a path glob and must stay inside the repository.
pub(super) fn takes_glob(key: &str) -> bool {
    matches!(
        key,
        "-g" | "--glob" | "--iglob" | "--include" | "--exclude" | "--exclude-dir"
    )
}

pub(super) fn not_allowed(flag: &str, cmd: &str) -> crate::api::Error {
    UNSAFE.with(format!("flag {flag:?} is not allowed for {cmd:?}"))
}

pub(super) fn needs_value(flag: &str) -> crate::api::Error {
    UNSAFE.with(format!("flag {flag:?} requires a value"))
}
