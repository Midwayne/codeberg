# Local operations

## Cited source replay

Parent `321923a0`. Use a release stack with two isolated projects.
The first has nested roots with a shared file name. The second contains a
different copy. The control expecting the first root for a line beyond its
file length failed. The reader chose the inner copy that contained the line.

```sh
python -m scripts.perf.runtime_citations "$LAUNCHER" --root "$RELEASE_ROOT"
```

Both listeners passed 17 checks each. Compare complete responses for
ambiguous paths, explicit keys, absolute paths under nested roots, links,
the 64 KiB cap and both line window fallbacks. Require 404 for missing
paths and attempted escapes. Reject empty paths and invalid lines. All
14 harness tests passed. No live source changes or timing claim. Remove
the replay to revert.

## Offline citation reader

Parent `4743fef1`. Reuse keyed root parsing, scoped path resolution and
the daemon's capped file reader. Prefer the innermost explicit root before
an explicit key. Fall back to the literal relative path, preserving catalog
order and selecting the first file with enough lines. Retry a truncated
read with 200 lines of context and finally the cited line if necessary.

```sh
make check
cargo build --locked --release --all-features --example citation_compare
python -m scripts.perf.runtime_citation_compare "$LAUNCHER" --root "$RELEASE_ROOT"
```

The Rust tests first failed without the reader. They cover an eligible
copy beyond the first eight roots and a literal path beginning with a key.
Use only the stopped synthetic trees for comparison. The reader performs
serial filesystem calls and retains matching windows until selection.
It does not handle browser cancellation or coordinate project deletion.
Keep the existing web handler. Revert the example, comparison and module
together. No latency claim.

All 28 offline comparisons matched live responses. The six invalid-query
checks remain at the HTTP boundary. Formatting, Clippy, 169 Rust tests and
14 harness tests passed. One macOS-only test skipped.

## Citation cancellation

Parent `1e6b52fc`. Require both listeners to abort a pending tool request
within three seconds of closing the browser connection and to return 504
at the 15 second deadline on an open connection.

```sh
python -m scripts.perf.runtime_source_cancel "$LAUNCHER" --root "$RELEASE_ROOT"
```

The Node preload holds only the fixture's read_file fetch before dispatch.
Removing signal propagation caused the disconnect check to time out.
Both listeners observed cancellation on disconnect and deadline, then
served a real follow-up read. Direct Node returned 504 after 15.03 s
and the Rust proxy after 15.02 s. This measures the existing timeout,
not filesystem interruption once the daemon has started reading.

Retain Node ownership. Before switching, pin the selected project through
deletion races, propagate cancellation through the Rust reader and rerun
the HTTP corpus with a measured benefit. No performance win claimed.
Revert the replay and shared polling helper extraction together.

## Skill discovery

Parent `58c77f4f`. Run as an unprivileged user so a mode-zero file
really denies reads.

```sh
python -m scripts.perf.runtime_skills "$LAUNCHER" --root "$RELEASE_ROOT"
```

The empty fixture failed the expected listing. With the fixture in place
both packaged listeners returned all four expected ordered lists, five
entries apiece. The selected project overrides a global definition and
disables it locally. A second project still sees the global skill enabled.
Removing the project and global files in turn exposed the next definition
without a restart. A malformed disabled list restored the default.

The corpus includes folded YAML, rejected aliases, paragraph fallback,
depth five versus six, ignored names, symlink entries, an unreadable file
and a repository outside the skill roots. Root substitution during reads,
concurrent deletion and cancellation remain untested. Both listeners still
use the agent. No performance claim. Revert the fixture to remove the probe.

## Offline skills

Parent `d0a97d17`. Compare each ordered listing with a separate Rust
process before advancing the synthetic fixture to its next state.

```sh
make check
cargo build --locked --release --all-features --example skills_compare
python -m scripts.perf.runtime_skills "$LAUNCHER" --root "$RELEASE_ROOT" \
    --reader "$RELEASE_ROOT/target/release/examples/skills_compare"
```

The replay failed without the reader. With the example built, all eight
responses matched including scopes, flags and descriptions. Use an
unprivileged account and trusted, disposable trees only. The example
assumes HOME and CODEBERG_HOME coincide and uses en-US collation for
this fixture. YAML is a dev dependency with alias expansion disabled.

This is a point comparison. Path checks can race replacement, the example
skips linked skill roots, and other locales, YAML edge cases, cancellation
and concurrent edits are unresolved. No latency claim or route change.
Revert the example, dependency, lockfile and optional replay flag together.

## MCP settings scope

Parent `a2008ea0` uses the same agent as `d0a97d17`. The packaged
listing warned about an invalid project entry but labeled the surviving
global stdio server as project-specific. Resolution had skipped the
entry while a second pass assigned scope by key presence alone.

```sh
make agent-check
python -m scripts.perf.runtime_mcp "$LAUNCHER" --root "$RELEASE_ROOT"
```

Keep the source of each accepted server during merge. Derive the list
from that snapshot, including disabled names. The built-in database
server defaults to project scope until a file replaces it. The standard
global and project files have their own labels. Other file sources
use the repository label.

On Linux both listeners returned the working global definition after
invalid and disabled overrides, applied a valid project HTTP override
and found a repository definition after removal. The second project
stayed enabled. Neither launched the marker command. Across 20 more
listings per listener, each process tree retained two inotify watches.
This measures persistent watch counts only. No latency claim. Revert
the loader and listing together. Writes and external tool ownership stay
with the agent.

The first watcher probe created the repository config directory during
the measurement and once observed a changed count. Precreate the directory
and wait for both registrations before comparing. Eight runs across this
build and the cancellation candidate then held steady at two watches.

## Skill cancellation

Parent `95ff2990`. Closing the client should cancel a pending skill file
read within three seconds. A different project must remain readable and
deletion must refuse the active project until work has settled.

```sh
python -m scripts.perf.runtime_skill_cancel "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_source_cancel "$LAUNCHER" --root "$RELEASE_ROOT"
```

A preload holds one synthetic document read before disk access. The
parent returned 409 for concurrent deletion but missed cancellation.
Both listeners now signal the held read, serve a fresh list, accept index
removal and reject the old selection with 404. Other projects remained
isolated. The shared response signal also preserves the citation timeout.

This is cooperative cancellation. Synchronous MCP parsing and an in-flight
directory listing can still finish. Keep discovery on Node pending Rust
lifetime, cancellation, YAML parity and performance evidence. Revert the
signal propagation, helper extraction and replay together. No speed claim.

## Search controls

Parent `496f7f1e`. Verify that opening Tools only reads status. Start the
packaged app with no projects, a synthetic saved search preference and
a preload that intercepts the private search control endpoint. The
preload records only operation and boolean state. It never starts or
installs a search service.

```sh
make agent-check
python -m scripts.perf.runtime_tools "$LAUNCHER" --root "$RELEASE_ROOT"
```

The parent sent six PUTs, including one per page read. The first GET
candidate kept polling on disconnect until the five-second timeout.
Both listeners now send a PUT at startup, four GETs including one
cancelled on disconnect, a PUT to turn search off and one final GET.
The cross-origin read was refused, the preference bytes stayed unchanged
while viewing, and a later change succeeded after cancellation.

No latency claim. The simulation does not test service installation.
Startup, agent use and explicit changes retain configuration authority.
Keep Node as owner pending launcher integration. Revert the control
split and startup call together to restore the previous behavior.

## In-flight citation reads

R3-3a4 · Parent `d0ff5438`. A disconnect already aborted the private
fetch. Verify that it also releases a file being read inside the daemon.
No source route changes. Use a disposable Linux home with a named pipe,
the release daemon, matching agent and launcher, Python and psutil.

```sh
make check
make launcher-check
make agent-check
python -m scripts.perf.runtime_source_stream "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_source_cancel "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_citations "$LAUNCHER" --root "$RELEASE_ROOT"
```

The control writes two chunks and closes the fixture normally. Require
the exact content in the response. For the cancellation case, wait for
the reader to open the pipe, write one chunk, close the HTTP connection
and keep offering small chunks. The writer must observe a broken pipe
within three seconds. A subsequent regular citation must succeed.

The parent returned the expected control bytes but continued reading for
the entire observation window after disconnect. This check is about
lifetime, with no speed or memory claim. It cannot interrupt a system
call blocked in the kernel. Project deletion exclusion and direct Rust
routing remain separate gates. Revert the request guard and read checks
together to restore the previous behavior.

Three runs per listener passed the interrupted stream and follow-up
checks. The existing deadline replay returned 504 after 15.00 seconds
on Node and 15.01 seconds through Rust. Both passed the citation corpus.
The API reference now distinguishes the 64 KiB output cap from full-file
line counting. Go checks and 169 Rust tests passed, with macOS CoreML
registration ignored on Linux.

A separate deletion replay found that a blocked read could outlive its
project request. R3-3a5 tracks the project lifetime fix. Keep source
routing on Node until the remaining gates pass.

The full agent check passed 2,274 tests with 23 skipped and a Vite size
warning. Chromium displayed the updated Tools guide before setup.

## Project lifetime during source reads

R3-3a5 · Parent `4e6c4cd9`. Hold a read in a named pipe on an
isolated project. Once the reader drains the first chunk, reject deletion
both with the HTTP request open and after disconnect. Require the daemon
to keep returning PROJECT_BUSY across an index retry and a temporarily
missing root. Then close the writer, reopen a real source and require a
successful removal followed by a 404 for the old project.

Use the release stack from the in-flight read replay above.

```sh
python -m scripts.perf.runtime_source_delete "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_projects "$LAUNCHER" --root "$RELEASE_ROOT"
```

The parent accepted deletion while the read was still blocked. Retaining
the router during tool dispatch fixed the simple case but failed on index
retry because the router was replaced. Track activity per project across
router generations instead. The first compile also identified the
preloaded startup router, which now uses the same lifetime mechanism.

No dispatch change or speed claim. Revert the project activity tracking
and tool extension together to restore the previous router lifetime.

Three trials per listener returned 409 during the blocked read, then
allowed deletion after release. The source stream and project replays
passed. The Rust suite passed 169 tests with one platform skip. Launcher
checks and the agent build passed with 2,274 tests, 23 skips and a Vite
size warning. Chromium opened the Projects guide before setup. A stalled
filesystem can still delay deletion until the operation returns.

## Registry citation comparison

R3-3a6 · Parent `527305a7`. Require both the keyed-root reader and the
registry to match each complete packaged citation or miss, while leaving
the two stopped project trees and catalog byte-identical. Use the
[offline citation commands](#offline-citation-reader) with the release
example built from the candidate. No provider, model or real home is used.

The initial tests lacked a registry reader and cancellation entry point.
The first test catalog omitted the required legacyId field. Correcting
the fixture allowed the default, selected and missing project assertions
to run. The original example rejected the new project arguments. The
updated replay compares 14 responses per reader on each listener, including
the project with a different copy. A separate test checks that reading
does not create project data directories.

Take the project lease and clone its roots under the catalog lock.
Release the lock before starting file work. Dropping the caller cancels
the worker between reads. A filesystem operation can still block. Unlike
the packaged tool, this offline reader skips nonregular files. Catalog
aliases, error responses, deadlines and measured benefit still need
review before any dispatch change. Keep the Node handler. Revert the
registry method, shared lookup and example changes together.

Both packaged listeners passed all 56 comparisons combined, with no
catalog or source byte changes. Formatting and Clippy passed, as did
171 Rust tests with one macOS-only skip. No latency claim.

## Queued citation lifetime

R3-3a7 · Parent `e19e489f`. A cancelled registry read queued on a
saturated worker pool must keep the project busy through an index retry.
After the worker returns, the same project must become available again.

```sh
cargo test --locked --release --all-features --lib cancelled_queued_citation
make check
```

Use one blocking worker and a channel to control admission. Poll the
citation once, then drop the caller while the job is queued. Retire the
router and require deletion to return 409. Release the channel and wait
for a job queued after the read to finish before checking availability.
The negative control dropped the lease before queuing the job and failed
the busy assertion. No timing assumptions or production changes. Remove
the test module to revert. The HTTP handler remains on Node.

The focused test passed 20 consecutive runs with the worker lease.
Formatting, Clippy and 172 Rust tests passed with one platform skip.

## Special file selection

R3-3a8 · Parent `61439480`. Distinguish an unsupported file type from a
missing path before choosing a different copy. The isolated reader must
leave the decision to its caller without opening a device or waiting on a
stream. Directories remain misses. A regular file named by an explicit
key still wins without probing unrelated roots.

```sh
cargo test --locked --release --all-features --test citations special_file
make check
cargo build --locked --release --all-features --example citation_compare
python -m scripts.perf.runtime_citation_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_source_stream "$LAUNCHER" --root "$RELEASE_ROOT"
```

The parent returned the second root's ordinary file when the first root
held a Unix socket with the same name. The isolated reader now reports
Unsupported for both implicit and explicit special files. Production
still uses Node. This check does not protect against a file being swapped
between metadata lookup and open. Revert the candidate classification
and its regression together. No timing claim.

Formatting, Clippy and 173 Rust tests passed with one platform skip.
The packaged stream control and cancellation replay passed on both
listeners. All 56 regular-file and missing-path comparisons matched.

## Warm registry comparison

The [disposable comparison](registry/README.md) for R3-3a9 matched all
response bodies. A 150.46 ms median paired reduction did not clear the
223.03 ms maximum difference in the unchanged control. Keep Node routing.

## Longer citation comparison

R3-3a10 compared [550 reads per batch](registry/long.md) after warmup.
The 1,234.36 ms paired reduction cleared the 594.56 ms noise threshold.
Keep production routing unchanged pending admission and error checks.

## Citation admission

R3-3a11 · Parent `c41d9761`. Preserve project selection, cache policy,
status, media type and response bodies for ambiguous and invalid reads.
Compare the ordinary proxy with the [disposable registry trial](registry/README.md).
Use fresh A and B builds, applying this additional patch on B after
registry.patch and before compiling. Never install either patch.

```sh
here=$PWD
(cd "$B" && git apply "$here/docs/benchmarks/daemon-runtime/R3-3/registry/admission.patch")
(cd "$B" && cargo build --locked --release --all-features --target-dir target --bin codeberg-d)
python -m scripts.perf.runtime_citation_admission "$LAUNCHER" --a "$A" --b "$B"
```

The first probe took the first of two project headers and returned its
source with 200. The ordinary listener rejected that selection with 404.
Requiring one explicit selection in the disposable probe restored
delegation and matching behavior. The replay checks both headers, an
unknown or omitted project, duplicate query fields, missing files,
invalid inputs and a root replaced by a link to the other project.
It requires the probe marker on the initial and follow-up successes only.

Both stacks returned 504 on a named pipe (15.02 s proxy, 15.01 s trial).
This exercises the delegated stream deadline. The direct registry timeout
can still fall back and start another read. Keep routing on Node. Use the
ordinary release build to roll back. No timing or resource win claimed.

## Direct citation deadline

R3-3a12 · Parent `fd85e4c1`. A caller that has waited 15 seconds for
the registry must get one 504. A second dispatch to Node would restart
the read and extend the deadline.

On disposable B only, apply the [deadline patch](registry/deadline.patch)
after the two [admission patches](#citation-admission). The delay header
withholds a completed result for 30 seconds. Never ship this injection.

```sh
here=$PWD
(cd "$B" && git apply "$here/docs/benchmarks/daemon-runtime/R3-3/registry/deadline.patch")
(cd "$B" && cargo build --locked --release --all-features --target-dir target --bin codeberg-d)
python -m scripts.perf.runtime_citation_deadline "$LAUNCHER" --root "$B"
python -m scripts.perf.runtime_citation_admission "$LAUNCHER" --a "$A" --b "$B"
```

With only the delay injected the Node preload detected a second file
read. Returning the timeout directly stopped the retry. The direct
response at 15.01 s matched the delegated pipe timeout at 15.32 s in
status, media type, cache policy and body. Follow-up and admission checks
passed, including both 15.01 s stream deadlines. All 15 harness tests,
Black, patch application and rustfmt passed after the workspace restart.

This is a simulated delayed completion. Keep production routing on Node
and use the ordinary release stack for rollback. No speed claim.

## Registry root validation

R3-3a13 · Parent `bca80fb0`. Validate the selected project's root list
inside the blocking worker before reading any copy. Reuse the keyed
parser's uniqueness rules without serializing catalog paths into lines.
Check cancellation between roots. Missing directories are skipped.
The offline registry declines aliases whose canonical path differs from
the stored path. A changed link must not redirect a registry read.

```sh
cargo test --locked --release --all-features --test citations registry_skips
make check
cargo build --locked --release --all-features --example citation_compare
python -m scripts.perf.runtime_citation_compare "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_projects "$LAUNCHER" --root "$RELEASE_ROOT"
```

A second directory with a duplicate key started missing. Once it appeared,
the parent silently returned the first copy. Require InvalidInput for that
case, a repeated directory or an empty key. An alternate Unix link must
return Unsupported even when a different root already contains the file.
This is a snapshot check. It cannot prevent filesystem changes during
a read. No timing claim or browser ownership change. Revert the shared
root check and registry call together.

All 56 citation comparisons matched. The packaged project selection,
mutation, restart and migration lock checks passed. Formatting, Clippy and
174 Rust tests passed with one macOS-only skip.

## Private citation listener

R3-3a14 · Parent `de082c8a`. Under an explicit daemon-only option,
serve regular-file successes for an unambiguous project even when the
private agent cannot respond. The [long replay](registry/long.md)
motivated this limited trial. No timing claim for the integrated reader.
The launcher does not select it. No probe headers or injected delays.

```sh
make check
python -m scripts.perf.runtime_citation_local --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_citation_stack "$LAUNCHER" --root "$RELEASE_ROOT"
```

The parent rejected the flag. The standalone check starts without it,
enables it and then rolls back on the same synthetic home. Eleven
successful cases must work without Node. Ambiguous requests and misses
must reach the absent agent and return 503. The search API stays separate.

The packaged replay adds the option in a temporary daemon wrapper.
Suspend only the disposable agent for the 11 known successes. Resume
it for the ordinary source, stream, deletion and admission replays.
The deadline unit test first failed without the resolution helper. It
requires a pending lookup to return 504 without proxy fallback.

Keep default selection, error handling and special files on Node.
The existing handler may repeat work on a delegated miss. Pending
deletion uses its current gate. Keep the launcher switch off pending
integrated measurement and review. Restart without the private flag
to roll back. No changes to storage, startup ownership or chat.

Formatting, Clippy and 175 Rust tests passed with one macOS-only skip.
All 15 harness tests passed. Standalone, packaged and ordinary two-listener
citation replays passed. The final packaged replay returned stream
timeouts at 15.01 s without the option and 15.03 s with it.

## Integrated citation measurement

R3-3a15 · [Integrated comparison and raw measurements](registry/integrated.md).
The private flag avoided all Node file reads in five 550-read batches.
Median paired reduction was 2180.13 ms against 1568.04 ms control noise.
The 15 harness tests, standalone rollback, packaged replay and syntax
checks passed. Keep the launcher gate closed for first-use measurements.

## First citation tradeoff

R3-3a16 · [First-use samples and commands](registry/first.md). The
private reader improved the median paired citation time by 163.47 ms but
added 214.04 ms to the next submit-to-text interval. Block launcher
selection and isolate the deferred work.

## Deferred project initialization

R3-3a17 · [Three comparisons](registry/handler.md) reproduced the
first-answer regression in TypeScript while retaining daemon file calls.
Both candidates defer project handler initialization. Keep routing gated.

## First-use project setup

R3-3a18 · [Setup timing](registry/setup.md) showed that project setup
moved to the first prompt. Learning service initialization took 117.12 ms
at the private-reader median. Keep the launcher gate closed.

## Learning service breakdown

R3-3a19 · [Startup timings](registry/learning.md) identified Knowledge
refresh, evaluation scheduling and watcher synchronization as the longest
steps on the empty fixture. Measure repository lookups before changing them.

## Empty Knowledge scans

R3-3a20 · [Empty and populated reads](registry/empty.md) showed 12 fewer
Git invocations on every empty launch. Populated counts held steady.
First-answer timing varied across layouts. Keep routing gated.

## Empty evaluation scans

R3-3a21 · [Evaluation scheduling](registry/evaluations.md) avoided four
more Git calls without active approved examples. Reordered roots reused
the same report. First-use routing still requires a separate comparison.

## Citation timing after empty scans

R3-3a22 · [First and repeat answers](registry/recheck.md) stayed within
the local limits on empty projects. The first-answer margin was narrow.
Measure populated projects before considering launcher selection.

## Citations with a saved finding

R3-3a23 · [Populated replay](registry/popgate.md) added 108.56 ms to the
first submit-to-text interval against 16.36 ms control variation. Keep
routing gated and inspect version checks during watcher setup.

## Project roots for source watches

R3-3a24 · [Path membership](registry/roots.md) saved eight Git calls on
populated launches. First submission after a private citation still took
216.05 ms longer than after a proxied citation. Keep the flag off.
