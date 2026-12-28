# Saved chat read contracts

## Browser pages

Parent `97abb6cc`. Use the same Linux stack and proxy wrapper as
[the sidebar replay](../R2-1/README.md#unchanged-launch-noise).
Each invocation creates separate synthetic JSON and offline-converted
SQLite homes. The second project uses the same chat id with no messages.

```sh
python -m scripts.perf.runtime_pages "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_pages "$PROXY_LAUNCHER" --root "$RELEASE_ROOT"
```

All four combinations returned the expected full objects. Each check
compares the response to an independent slice of the original 403-message
record, including a Unicode title, pin, parent and nested custom part.
A limit without offset still returns the full record. The default page
has 100 messages, a requested 999 caps at 400, and offset 400 returns
the last three. End and maximum safe offsets return empty arrays.
Negative, fractional and unsafe offsets, zero limit and invalid limit
returned 400. A missing chat returned 404. The other project returned
its independent empty record. A negative control expecting 401 messages
for limit 999 failed as intended.

This captures response parity only. The JSON agent still parses the
whole record. R2-2b will check whether a streaming reader can retain
only the selected messages while preserving metadata and rejecting
damaged or misdirected records. No listener switch or speed claim.

## Stored JSON pages

Parent `7466855c`. Build the Unix comparison example separately from
the packaged server. Run against the disposable fixture only.

```sh
cargo build --release --locked --all-features --example page_compare
python -m scripts.perf.runtime_pages "$PROXY_LAUNCHER" --root "$RELEASE_ROOT" \
  --reader "${CARGO_TARGET_DIR:-target}/release/examples/page_compare"
```

The reader scans the entire JSON stream. It materializes metadata and
at most 400 selected messages. It skips other messages with Serde's
ignored-value visitor, including content after the page. This still
costs a full file scan and a selected large message can consume
substantial memory. Stored blob references stay unresolved until
R2-2d. This experiment makes no latency, disk or RSS claim.

The caller supplies a trusted project store. Relative file opens refuse
links and non-regular chat files. The reader fails closed on mixed
stores, mismatched ids, duplicate top-level fields, invalid page sizes
and trailing data. The comparison does not authorize project access,
implement HTTP error mapping or change any listener.

Both listener replays matched all five JSON pages. The focused test
skips nested data beyond the normal JSON value depth before and after
the requested page, and fails when that same data is selected. This
is a known limit on selected values. The full Rust check passed 141
tests with the macOS-only CoreML check ignored.

## Stored SQLite pages

Parent `d3ed2ace`. Use the same page command as for JSON. The example
now checks both formats. Rebuild the release worker and examples first.

```sh
cargo build --locked --release --all-features --bin codeberg-d \
  --example page_compare --example sidebar_compare
CODEBERG_AGENT_WORKER="$RELEASE_ROOT/target/release/codeberg-d" \
  npm test --prefix agent -- src/web/sessions/native.test.ts
```

The worker and comparison share a parameterized query scoped to the
chat, starting position and limit. A read transaction covers the header
and payloads. The comparison strips the internal turn count, then
decodes the selected strings after committing the transaction. The
worker still sends strings to Node and supports its existing unlimited
full load. The comparison opens an existing database read-only. SQLite
can maintain WAL side files. No application route or schema change.

The SQL test puts invalid payloads on both sides of a two-message
window and in another chat. The selected page succeeds in position
order. Selecting a damaged payload fails. Both packaged listeners and
both direct readers matched the R2-2a pages, and the R2-1 sidebar
capture still matched. The five native tests and 14 harness tests
passed. Rust checks passed 142 tests with macOS CoreML ignored.

## Attachment pages

Parent `15a1799b`. Run the same packaged build with disposable stores.

```sh
python -m scripts.perf.runtime_attachments "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_attachments "$PROXY_LAUNCHER" --root "$RELEASE_ROOT"
```

Each replay opens three separate one-message pages and an independent
project with the same chat id. A 1 MiB data URL appears twice on the
middle page, including a nested reference. An object carrying both
the reference field and an extra field stays literal. In JSON the
last page references a digest present only in a sibling chat and
another project. Both listeners returned the missing-content notice.
Expecting the sibling text failed on that page as intended.

All four combinations passed. The SQLite conversion checks blob
integrity and stores restored text inline, so its input uses only
available blobs. This check does not cover hostile links or corrupted
content. No live homes were read or migrated.

## Selected blob restoration

Parent `41c63179`. Rebuild the page example and pass it to the
[attachment replay](#attachment-pages) for each listener.

```sh
cargo build --release --locked --all-features --example page_compare
python -m scripts.perf.runtime_attachments "$PROXY_LAUNCHER" --root "$RELEASE_ROOT" \
  --reader "${CARGO_TARGET_DIR:-target}/release/examples/page_compare"
```

Only the selected JSON page and metadata are visited. A single-field
object with a lowercase 64-digit hex digest is resolved under the open
store, in the selected chat's blob folder. Duplicate references share
a read within the page. The reader returns the existing notice for
missing files. It fails on links, non-regular files, invalid UTF-8
and other I/O errors. Node can replace unreadable files with a notice,
so errors still need a routing decision. No digest verification is
claimed. Retained strings and repeated output copies can be large.
SQLite pages use already restored values from offline conversion.

Before implementation the direct reader failed the second page and the
linked-directory test failed. After implementation both listeners and
readers matched all attachment pages. The ordinary page replay passed.
A linked blob root, chat directory or file fails only when the affected
message is selected. Rust checks passed 143 tests with macOS CoreML
ignored. All 14 harness tests passed.

## Search contract

Parent `5d9ddb8a`, same packaged setup as the page replay.

```sh
python -m scripts.perf.runtime_chat_search "$LAUNCHER" --root "$RELEASE_ROOT"
python -m scripts.perf.runtime_chat_search "$PROXY_LAUNCHER" --root "$RELEASE_ROOT"
```

Both stores and listeners matched the full ordered result objects for
seven queries. These cover accented case folding, Greek final sigma,
emoji context windows counted in UTF-16 units, multi-part text, title
before message, a generated assistant id, excluded system and non-text
content, blank input and 100 hits out of 104 matching messages. A
second project with the same chat id returned no matches.

The first comparison used the wrong synthetic message id spelling.
Both stores returned `m-0` where the test expected `m0`. The replay
now uses the fixture generator's ids. The earlier page fixture also
had a dangling pin. It now points at the actual message, and the
four page comparisons still pass. No runtime behavior changed.

## Message matching

Parent `22a8fe7c`. The standalone example reads synthetic messages
from stdin. The replay compares the seed chat's message hits with the
same expectations used for both packaged stores. Titles, store order
and global limits are separate from the per-message comparison.

```sh
cargo build --release --locked --all-features --example search_compare
python -m scripts.perf.runtime_chat_search "$PROXY_LAUNCHER" --root "$RELEASE_ROOT" \
  --messages "${CARGO_TARGET_DIR:-target}/release/examples/search_compare"
```

Node 24.22.3 used en-US. The comparison uses Rust Unicode lowercase,
JavaScript whitespace rules and UTF-16 offsets. Locale-specific mappings
and Unicode version differences remain unverified. JavaScript slices can
split a surrogate pair. A paw emoji followed by 54 ASCII letters and
`match` produced a snippet starting with a lone low surrogate in Node.
Rust declines the comparison instead of changing the snippet. Any future
routing decision must preserve the Node path for unsupported cases.

```sh
node scripts/perf/runtime_message_windows.mjs "${CARGO_TARGET_DIR:-target}/release/examples/search_compare"
```

The direct TypeScript comparison matched 42 well-formed cases and
declined all three split-surrogate cases. The packaged replay and
synthetic seed messages matched across the seven queries. The two
agent matcher tests, 14 harness tests and 145 Rust tests passed,
with the macOS-only CoreML test ignored. No performance claim.

## JSON chat search

Parent `4601e8fa`. The Unix comparison searches ordered sidebar rows
and loads one conversation at a time. It restores spilled user and
assistant text only. A test puts a linked tool payload next to a
valid text reference. No file URL, reasoning or tool output needs
to be opened. A large chat is still materialized, metadata misses
can require another scan, and a concurrent write between listing and
loading is not a consistent snapshot. Use offline copies only.

```sh
cargo build --release --locked --all-features --example search_compare
reader="${CARGO_TARGET_DIR:-target}/release/examples/search_compare"
python -m scripts.perf.runtime_chat_search "$PROXY_LAUNCHER" --root "$RELEASE_ROOT" \
  --messages "$reader" --reader "$reader"
```

An eighth query checks a boundary discovered in both original stores.
After 99 matching messages, a title in the next chat brings the count
to 100. Its first matching message is still included because the agent
checks the limit after a message hit or at a chat boundary. Both
stores returned 101 results. Preserve that behavior for comparison.
A change to the cap would need its own compatibility decision.

An early run used the preceding stdin-only example while compilation
was still in progress and ended at EOF. After the release build the
direct JSON reader matched all eight results. Both packaged listener
modes passed, as did the matcher cases, two agent tests, 14 harness
tests and 146 Rust tests. macOS CoreML remains ignored.

## SQLite chat search

Parent `e2345ffc`. Run the [JSON search command](#json-chat-search)
with the rebuilt release example. The same flag now compares both
stores with the browser results. The SQLite comparison holds a read
transaction across the worker's candidate query and the original
payloads. It loads candidate conversations one at a time and uses
the same message decoder as SQLite paging. The query uses the
existing folded columns and, for eligible strings, the trigram index.
A two-character test provides no FTS table and places an invalid
payload in an unrelated chat. Selecting that chat must fail.

The reader assumes a healthy worker-maintained index. Long read
transactions may prolong WAL retention. The command is for disposable
copies only and does not exercise concurrent catalog or session edits.

Both direct readers matched the eight queries. The sidebar and page
comparisons, five native tests, two agent matcher tests and 14 harness
tests passed. Rust checks passed 147 tests with macOS CoreML ignored.
The Unicode window comparison still matched 42 and declined three.

## Pinned search contract

Parent `ca1ae575`. Repeat the [packaged search replay](#search-contract).
Seven scoped cases and an invalid scope check now run alongside all
unscoped queries. Empty pinned-chat searches return titles. Empty
pinned-message searches return text previews, including a UTF-16
truncation, for explicit message ids only. A nonempty search also
matches an id synthesized from the original position. Hits follow
conversation order even if the pins are reversed, and an unmatched
pin contributes no hit. An unknown scope returns 400.

Both stores and both listeners passed. Removing the synthesized pin
in a disposable JSON copy failed the filtered pinned-message assertion.
Ten agent tests and 14 harness tests passed. No new route or timing
claim. The comparison executable still handles only unscoped queries
at this checkpoint.

## Pinned chat comparison

Parent `3240b542`. Rebuild the search example and rerun the
[search command](#json-chat-search). The executable also accepts
`pinned-chats` after the store path. The default stays `all`.
Filtering happens before loading candidate messages. Blank input
returns every pinned title and avoids the message query. JSON can
still scan transcripts to obtain missing metadata.

The SQL fixture checks that even a candidate with an unreadable payload
is skipped when unpinned. After pinning that row a blank search must
return the title without decoding the damaged message. This comparison
does not change browser search or write pins.

Both direct readers matched all three pinned-chat cases and the original
eight searches. Fifteen agent tests, 14 harness tests and 147 Rust tests
passed with macOS CoreML ignored. The Unicode comparison still matched
42 and declined three.

## Pinned message comparison

Parent `b8d85903`. Rebuild the search example and use the
[search command](#json-chat-search). The final argument on a direct
store comparison can now be `pinned-messages`. Both stores use
private candidate metadata to skip chats without pins. Search hits
and public sidebar rows exclude the pin id set. JSON skips spilled
text in unselected messages. Both stores still load candidate
conversations. This comparison assumes stable metadata on offline
copies. Recheck pin freshness before live routing.

A blank query normalizes whitespace then takes the first 150 UTF-16
units, adding an ellipsis if longer. It uses explicit ids only.
A query with text uses the original message index for fallback ids.
The same surrogate boundary limitation applies to previews.

Both readers and listeners passed all seven scoped cases, the eight
unscoped searches and the sidebar capture. A linked text blob on an
unpinned message fails ordinary search and is skipped for both pinned
message queries. The test also checks pin ids stay private. Rust
checks passed 148 tests with macOS CoreML ignored, plus 15 agent
tests and 14 harness tests. The Unicode comparison matched 42 and
declined three.

## Unchanged browsing

[Raw trials](unchanged/samples.jsonl) and [paired summary](unchanged/summary.json).
Both sides use release `64d793eb`, the [sidebar host and versions](../R2-1/README.md#unchanged-launch-noise)
and the [R0-2b setup](../R0-2b/unchanged/README.md). The servers start
directly, with the deterministic 2 ms embedding worker. Go startup,
React rendering and proxy latency are outside this comparison.

```sh
python -m scripts.perf.runtime_bench --journey browse \
  --a "$LAUNCHER" "$RELEASE_ROOT" --b "$LAUNCHER" "$RELEASE_ROOT" \
  --pairs 5 --chats 90 --inputs 51 --out "$NEW_RESULTS_DIRECTORY"
```

Fresh JSON home per trial, shared Chromium with a new context each
time, OS cache uncontrolled, no browser throttling. All ten trials
passed the indexing checks, page slice, title search, edits, deletion
and project isolation checks. There were 818 overlapping code searches.

| Operation (ms) | Median A | Median B | Median absolute difference | Maximum absolute difference |
|---|---:|---:|---:|---:|
| Page | 7.2 | 6.6 | 1.7 | 33.9 |
| Chat search | 62.8 | 54.5 | 19.1 | 76.9 |
| Concurrent code search | 2.55 | 2.73 | 0.69 | 2.04 |

Page and search responses were 354 and 138 bytes. Across the entire
journey the web process read 1080012 and 1080117 median logical bytes
(A and B). Both web and daemon median physical reads were zero in
each group. Linux process counters include non-file reads and can
include reaped children. They cannot isolate the cost of one request.

For R2-2g2 compare each operation independently against its paired
parent. Require at least four faster pairs and a median saving greater
than twice the corresponding median absolute difference to consider
a longer test. Block promotion if concurrent search regresses by more
than 0.69 ms, results differ or any recovery or project gate fails.
These small samples cannot establish tail behavior or justify rollout.

## Isolated browsing comparison

Parent `e41840d4`. A is unchanged. B is a disposable copy of A
with the [search patch](search-only.patch) and [page addition](add-page.patch). This tests
a subprocess per operation behind the existing agent checks. It
includes a metadata check before page selection, spawning, parsing
and copying. It does not predict the cost of a resident reader.
The experiment passes a synthetic query as a command argument and
limits stdout to 16 MiB. Never use it with private or live data.

In the disposable checkout only, with its own agent sources and
the same UI assets and release binaries as A, run the following.

```sh
git apply --unidiff-zero docs/benchmarks/daemon-runtime/R2-2/search-only.patch
git apply --unidiff-zero docs/benchmarks/daemon-runtime/R2-2/add-page.patch
cargo build --release --locked --all-features --example page_compare --example search_compare
npm run build --prefix agent
```

Make the examples available in B's `target/release/examples` directory.
Run the page, search and attachment replays above with the proxy
launcher and B as the root. Repeat the [unchanged browsing](#unchanged-browsing)
command with B as the second root, no other changes. The timed
journey uses the direct browser API, a fresh JSON fixture per launch
and a simulated embedding worker. No SQLite timing is inferred.

[Five paired trials](candidate/samples.jsonl) · [Summary](candidate/summary.json)

| Operation | A median (ms) | B median (ms) | Paired B − A (ms) | Maximum absolute difference (ms) |
|---|---:|---:|---:|---:|
| Page | 5.5 | 13.1 | +8.4 | 17.8 |
| Chat search | 72.5 | 27.8 | −50.8 | 90.7 |
| Concurrent code search | 1.92 | 1.79 | +0.06 | 0.45 |

All ten journeys passed, with 663 overlapping code searches. The
packaged proxy also matched the page, attachment and search fixtures
on both stores. Paging regressed in all five pairs. Reject this page
variant. Chat search improved in four pairs, clearing the threshold
for a longer test. This does not isolate the effect of the preceding
page call.

HTTP body sizes stayed at 354 and 138 bytes. The example stdout on
the same deterministic fixture was an additional 354 bytes for
`page_compare json STORE seed 1 3` and 138 for
`search_compare "Synthetic row" json STORE all`. These counts exclude
arguments, framing and process startup. Across each entire journey
the median paired change was +36295 logical web read bytes and +214
read calls. Median physical reads were zero on both sides, for both
web and daemon. No cold-disk inference is possible.

For the longer comparison build B again from a fresh copy with only
the search patch applied. Use ten pairs and all other settings unchanged.
Both patch sequences reproduced the exact experiment source files.

[Ten search-only pairs](repeat/samples.jsonl) · [Summary](repeat/summary.json)

All 20 journeys passed, with 1530 overlapping code searches. Chat
search improved in every pair (A median 63.55 ms, B 28.20 ms).
The paired median saving was 34.25 ms, ranging from 13.7 to 92.7 ms.
That fell below the 38.2 ms screening threshold on repeat. Concurrent
code search changed by −0.23 ms paired median. Web logical reads rose
by 25371 bytes paired median and median physical reads stayed at zero.
Both response sizes were unchanged.

Keep search as a comparison. The direction was consistent on this
fixture but the repeat missed the threshold, and the subprocess
transport has size, privacy and Unicode limitations. Neither patch
is part of the application build.

## Read dispatch gate

Parent `0ee698ba`. Build both examples in the candidate's release
tree and use the ordinary launcher. Repeat with the unchanged stack,
the two-patch experiment and the search-only experiment.

```sh
python -m scripts.perf.runtime_read_recovery "$LAUNCHER" \
  --root "$RELEASE_ROOT" --candidate "$CANDIDATE_ROOT"
```

Each case uses a separate synthetic home. The first request is either
a page or a search for the same journaled message. Both direct readers
missed it before recovery in JSON and SQLite. All 12 first requests
through the Rust listener returned the recovered message. The same
chat id in another project stayed separate and an unknown project
returned 404. After shutdown, the offline results agreed. All 12
homes reopened on the unchanged Node listener with identical results.
The replay checks listener ownership on both launches. Hiding the
synthetic journal caused both first-read checks to fail as intended.

Keep Node for both operations. Direct paging before recovery returns
stale data and the subprocess regressed timing. Direct search before
recovery also returns stale data. The search-only timing repeat missed
the screening threshold. Preserve the comparisons for work after R2-5.
Unresolved routing issues include unreadable attachment behavior,
locale differences, surrogate boundaries and writes racing metadata
reads. There is no shipped reader switch or application rollback step.
