Start in [Learning](/docs/learning): approve examples with **Test the agent** and give them independent ground truth.

## Automatic evaluations

1. In **Settings → Learning**, turn on **Enable learning** and **Dataset capture**, then open its **options** and turn on **Evaluations**.
2. In **Models**, set the chat model and, optionally, the **Evaluation judge**.
3. Approve a test example. Codeberg evaluates it, and rescans at startup and every two minutes.

| Stage | Does |
| --- | --- |
| Retrieve | Search the project index for up to ten passages |
| Answer | Ask the chat model for a fresh answer |
| Judge | Score it with the judge (skipped when off) |
| Record | Save scores with task, commit, model, and rubric |

Results appear under **Evaluation results** in **Training**, for the project selected in the header, with scores and who judged them.

::: details How runs behave
- This is a read-only baseline: no past answers, knowledge, or history recall, and not the full interactive agent.
- Automatic scans check project versions only when there are active approved examples. If the current commit differs from the reviewed one, Codeberg skips the example and leaves your files alone.
- Model changes queue new comparisons; matching finished runs are reused.
- One task at a time; each request is capped at 2,048 output tokens and two minutes. Errors retry up to five times.
- Statuses: completed, retrying, failed, superseded, skipped. The API is `/api/learning/evaluations`.
- Calls cost tokens and appear under learning usage. Calibrate judge scores against human review before gating releases on them.
:::

## Choose the judge

The judge scores the chat model's fresh answer against the one you reviewed; subagent reports are never judged. By default it is the chat model grading itself, so results are marked `self_graded: true`. Choose a different model at least as capable under **Models → Evaluation judge**.

Turn the judge off in the same place to score with model-free checks only: exact match against `expected`, and valid JSON when `output_format` is `json`. Examples with neither get no score. Changing the judge queues new comparisons.

## Compare reports

Keep the examples and the chat and judge models fixed between runs you compare. Each score has scored, skipped, and error counts; compare coverage as well as quality.

To score outputs from a model or agent outside Codeberg, download the **Held-out evaluation examples** in **Training** and score them with your own tools.
