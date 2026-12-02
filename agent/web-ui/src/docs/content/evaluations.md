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

Results are saved with the project. There is no reports screen yet: open `/api/learning/evaluations` in the browser tab where Codeberg runs to read them as JSON.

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

## Compare reports

Keep the examples and the chat and judge models fixed between runs you compare. Each score has scored, skipped, and error counts; compare coverage as well as quality.

To score outputs from a model or agent outside Codeberg, download the **Held-out evaluation examples** in **Training** and score them with your own tools.
