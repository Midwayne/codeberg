You review every example before it is used. Data and settings belong to the selected project. To make answers better without training, see [Knowledge](/docs/knowledge).

::: flow From chat to training data
- Record — With **Record chats and feedback** on, answers, tool runs, and your ratings are saved locally.
- Derive — **Dataset capture** turns them into candidate examples: retrieval pairs, solved answers, preference pairs, RL tasks.
- Review — In **Training**, you choose **Teach the agent** or **Test the agent** for each example.
- Export — **Download training data** in **Training** saves approved examples as JSONL.
- Train elsewhere — Fine-tuning and RL runs happen outside Codeberg; held-out examples feed [Evaluations](/docs/evaluations).
:::

> **Codeberg collects, reviews, exports, and evaluates data.** Training jobs and RL runners run outside the app.

While knowledge or learning data is being updated in the background, a small 3D brain appears in the header beside **Search**: the lines inside it light up from front to back, then go dark while the brain spins, until the work finishes. Hover it to see **Learning your preferences**.

## What you can collect

| Data | For |
| --- | --- |
| Query, relevant chunks, reviewed hard negatives | Embedding or reranker training |
| Solved answers and tool trajectories | Supervised LLM post-training |
| Chosen vs. rejected answers to one question | Preference tuning |
| Tasks, commits, observations, verifiable outcomes | Reinforcement learning (RL) environments |

A **hard negative** is a plausible search result reviewed as irrelevant; an uncited file is not one automatically. Records include tools, observations, evidence, commits, and model and timing metadata, but never private model reasoning.

## Enable collection

In **Settings → Learning** for the project. **Record chats and feedback** is under **Learning history** options; **Training review** and **Evaluations** are under **Dataset capture** options.

| Switch | Does |
| --- | --- |
| **Enable learning** | Master switch for learning, knowledge, and notes. |
| **Record chats and feedback** | Save interaction history. |
| **Dataset capture** | Derive candidates; pick example types separately. |
| **Training review** | Allow training approvals. |
| **Evaluations** | Allow held-out approvals and automatic evaluations. |

Knowledge has its own [switches](/docs/knowledge#memory-settings) and works without collecting training data.

## Review examples

With training review on, open **Training** in the header:

| Choice | Means |
| --- | --- |
| **Teach the agent** | Approve as training data. Nothing is trained. |
| **Test the agent** | Hold out for evaluation; may queue model calls. |

Evaluations need independent ground truth: expected files, symbols, a dependency path, a test, or a reviewed answer. An answer's own citations are not proof. Codeberg keeps related questions on the same side of the train/test split. Changed feedback can undo an approval, so review again before re-exporting.

## Export data

1. Open **Training** in the header.
2. Under **Download training data**, choose a dataset.
3. Choose **Download JSONL**.

Files cover the project selected in the header. A file can be empty until you review examples.

::: details Export types
| Dataset | Contains |
| --- | --- |
| **Retrieval examples (embedding)**, **Retrieval examples with reviewed negatives** | Query and relevant chunks; the latter adds a reviewed negative |
| **Solved answers (chat format)** | Approved solved user/assistant pairs |
| **Preference pairs** | Chosen/rejected pairs for the same question |
| **Held-out evaluation examples** | Held-out examples with their reviewed answers |
| **Saved knowledge** | Versioned knowledge for offline review |

To give knowledge to an agent that cannot read the code, use a [memory pack](/docs/knowledge#share-memory-with-other-agents).

For automatic evaluations and comparing models, see [Evaluations](/docs/evaluations).
:::

## Build an RL environment

Codeberg derives candidates for RL with verifiable rewards: tasks, provenance, tools, successful runs, and proposed rewards. Proposed checks need review; recorded test output does not prove a check can rerun. There is no RL dataset download or built-in trainer; candidates are in training review and the local records.

::: details What an external runner still needs
| Piece | Work |
| --- | --- |
| Reset | Restore the pinned commit, dependencies, fixtures, indexes, per-episode state |
| Actions | Tools, observations, permissions, limits |
| Reward | A validated independent check; success and cost rules |
| Evaluation | Episode budgets and held-out task families |

For a route-tracing task, the check might list the required files, symbols, and path at a pinned commit.
:::

## Costs and cleanup

Recording and deriving candidates make no model calls, and approval starts no training. Automatic evaluations use the chat model and judge, shown under learning usage. `CODEBERG_LEARNING_USE=false` turns the subsystem off after a restart and keeps data. Deleting only indexes keeps it; deleting full project history removes it. See [Data and maintenance](/docs/storage).
