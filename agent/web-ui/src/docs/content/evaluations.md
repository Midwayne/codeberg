Start in [Learning](/docs/learning): approve examples with **Test the agent** and give them independent ground truth.

## Automatic evaluations

1. In **Settings → Learning**, turn on **Enable learning**, **Dataset capture**, and **Evaluations**.
2. In **Models**, set the chat model and, optionally, the **Evaluation judge**.
3. Approve a test example. Codeberg evaluates it, and rescans at startup and every two minutes.

| Stage | Does |
| --- | --- |
| Retrieve | Search the project index for up to ten passages |
| Answer | Ask the chat model for a fresh answer |
| Judge | Score it with the judge (skipped when off) |
| Record | Save scores with task, commit, model, and rubric |

```sh
codeberg learning eval-reports
```

::: details How runs behave
- This is a read-only baseline: no past answers, knowledge, or history recall, and not the full interactive agent.
- Examples whose commit does not match are skipped; repositories are not restored.
- Model changes queue new comparisons; matching finished runs are reused.
- One task at a time; each request is capped at 2,048 output tokens and two minutes. Errors retry up to five times.
- Statuses: completed, retrying, failed, superseded, skipped. The API is `/api/learning/evaluations`.
- Calls cost tokens and appear under learning usage. Calibrate judge scores against human review before gating releases on them.
:::

## Choose the judge

The judge scores the chat model's fresh answer against the one you reviewed; subagent reports are never judged. By default it is the chat model grading itself, so results are marked `self_graded: true`. Choose a different model at least as capable under **Models → Evaluation judge** (terminal: `CODEBERG_JUDGE_MODEL`).

Turn the judge off (terminal: `CODEBERG_JUDGE_USE=false`) to score with model-free checks only: exact match against `expected`, and valid JSON when `output_format` is `json`. Examples with neither get no score. Changing the judge queues new comparisons.

## Score retrieval runs

```sh
codeberg learning metrics             # past attempts vs. reviewed answers
codeberg learning score runs.jsonl    # results from an external model or agent
```

Reports cover retrieval recall, file and symbol hits, success, tools, tokens, and latency. These score recorded runs; they do not run a model.

## Score candidate outputs

Give the reviewed example an independent `expected` value, optionally with `"output_format":"json"`:

```json
{"expected":"3","output_format":"json"}
```

Then supply one line per candidate in `runs.jsonl` (`model` and `context` optional) and score it:

```json
{"eval_id":"example-...","output":"3","model":"candidate-v1","context":["The function returns 3."]}
```

```sh
codeberg learning score-outputs runs.jsonl
```

| Metric | Checks |
| --- | --- |
| `exact_match` | Literal equality, ignoring key order |
| `valid_json` | JSON syntax only, not a schema |

Neither judges the meaning of prose. Retrieval examples also need their file, symbol, or path answer.

## Add a model judge

```sh
codeberg learning score-outputs runs.jsonl --judge provider:model
```

This sends the question, output, and reference or context to the provider, and costs tokens.

| Metric | Compares |
| --- | --- |
| Factuality | Claims against the reviewed expected answer |
| Faithfulness | Claims against the context the candidate was given |

Rubrics return 0, 0.5, or 1 with a short reason. Judge scores never approve training data.

## Compare reports

Keep task IDs and candidate and judge models fixed between reports. Each metric has a mean with scored, skipped, and error counts; compare coverage as well as quality. Missing runs are listed and left out of means. Provider errors exit nonzero; unknown or duplicate IDs are rejected.
