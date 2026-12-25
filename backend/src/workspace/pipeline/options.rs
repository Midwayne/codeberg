use super::UNSAFE;
use crate::api::Result;

pub(super) struct Options {
    pub switches: &'static str,
    pub values: &'static str,
    pub long: &'static str,
}

// Each entry lists switches, short options taking values and exact long names.
// A trailing '=' requires a value. Never pass long-option abbreviations through.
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
    };

    Ok(Options {
        switches,
        values,
        long,
    })
}
