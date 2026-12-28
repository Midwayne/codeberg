# Run admission and journal checks

## Concurrent admission

Parent `e5336ae2`. Build the release stack as for the
[session checks](../R2-3/README.md). Use the normal launcher and
isolated demo homes. No provider credentials are needed.

```sh
python -m scripts.perf.runtime_admission "$LAUNCHER" --root "$RELEASE_ROOT"
```

Two clients submit the same request together. Require the same running
id. Pause the scripted grep before dispatch, disconnect one subscriber,
and reject both a changed body under the original id and a second
request id during the active search. Release the call and collect all
events from the remaining subscriber. Repeat the identical request
and compare the stream and cursor after tool input before and after a
direct-listener restart. Verify one journal, one matching tool start
and completion, identical outcomes and exactly one grep dispatch.

The control expecting conflict for an identical retry received 200.
The general trace also saw two tool endpoint calls, so the fixture
counts only grep by name and records no arguments. JSON and SQLite
passed on both listeners twice. The original browser and worker
contracts and 14 harness tests passed. This checks one read-only
demo tool and a subscriber disconnect. Process death and durability
need independent probes. No production route or timing change.
