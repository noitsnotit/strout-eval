# strout-eval

strout-eval checks how well LLM APIs handle **structured outputs**: answers that have to fit a JSON Schema, and
tool calls whose arguments have to fit one.

You pick some tests and some models. It sends every test to every model, grades each reply, and shows the results
side by side. It works with the OpenAI Responses API and the Anthropic Messages API.

## Why it exists

Both providers promise output that matches your schema, but they accept different parts of JSON Schema. A schema
that one API takes as it is, the other rejects. The usual fix is to rewrite the schema, for example by moving a
constraint into a description, and that can cost accuracy. So three different things can go wrong:

1. the API **refuses the schema**;
2. the API accepts it, but the reply **does not match** it;
3. the reply matches, but the **values are wrong**.

strout-eval tells these apart. It sends each schema exactly as the test wrote it, never a repaired version, so what
you see is what your own code would get. Rewritten schemas are tested too, as separate tests next to the original,
which shows what each workaround costs.

## How a reply is graded

Every call ends in exactly one outcome. The checks run in this order and the first one that fails decides:

| Outcome | What happened |
|---|---|
| `schema_rejected` | The API refused the request because of the schema or tool definition |
| `api_error` | The request failed for another reason, after retries |
| `refusal` | The provider flagged the reply as a refusal |
| `truncated` | The reply was cut off by the token limit |
| `invalid_json` | The reply is not JSON, or there is no reply |
| `schema_violation` | Valid JSON that does not match the schema that was sent |
| `constraint_violation` | Matches the schema that was sent, but breaks a rule the test had moved into a description |
| `wrong_answer` | The right shape with the wrong values |
| `pass` | Everything checks out |

## Quick start

You need [Rust](https://rustup.rs) and Node 20 or newer.

```sh
git clone https://github.com/noitsnotit/strout-eval && cd strout-eval
cd frontend && npm install && npm run build     # build the web UI
cd ../backend && cargo install --path .         # install the `strout-eval` command
strout-eval                                     # then open http://127.0.0.1:8787
```

Then, in the browser:

1. **Add an API key** on the Providers page. (Or set `OPENAI_API_KEY` / `ANTHROPIC_API_KEY` before you start.)
2. Click **New evaluation**, tick a dataset and one or more models, and start it.
3. **Read the result.** Tests run down the side, with one column per run. Click a cell to see the request that was
   sent, the reply, and the reason for its outcome.

A good first run is `strout-spellings` with one inexpensive model from each provider: 68 tests that show most
clearly what each API accepts.

## The built-in tests

Ten datasets come with the program, 968 tests in all. You choose which ones to run each time.

| Dataset | Tests | What it tells you |
|---|---|---|
| `strout-keywords` | 437 | Which JSON Schema keywords and schema shapes each API accepts, in final outputs and in tool parameters |
| `strout-limits` | 132 | Where the size limits are: nesting depth, number of properties, enum size, number of tools, schema size, output length |
| `strout-spellings` | 68 | The same task with the schema written several ways: what each workaround costs |
| `strout-documents` | 26 | Turning business documents (invoices, statements, contracts) into records |
| `strout-records` | 19 | Turning messy text (résumés, email threads, logs) into records |
| `strout-transform` | 41 | Classification, entity extraction, deduplication, normalising dates and amounts |
| `strout-reasoning` | 38 | Answers that need calculation or judgement, and generating configs, queries and forms |
| `strout-tools` | 93 | Function calling: choosing the tool, knowing when not to call, getting the arguments right |
| `strout-robustness` | 85 | Awkward cases with a right answer: escaping, unicode, big numbers, conflicting instructions, truncation |
| `strout-observe` | 29 | Cases where the right behaviour is debatable. Look at what models do; do not read it as a score |

Every test comes with a known-good answer, and all of them pass their own grading offline. **The suite has not been
run against the real APIs yet**, so expect to find a few tests that need adjusting on the first real run.
[docs/test-suite.md](docs/test-suite.md) describes what each dataset covers, how the suite was checked, and what to
set for the two large ones (`--timeout 240`).

## From the command line

The same program is a command-line tool that uses the same database as the web UI, so anything you start in one
shows up in the other. This is the easiest way for scripts and coding agents to run evaluations and read results.

```sh
strout-eval datasets                                   # what can be run
strout-eval run -d strout-spellings -m openai/gpt-6-luna -m anthropic/claude-haiku-5-5
strout-eval show grp_XXXX --json                       # results, per test, with every failure
```

Full reference: [docs/cli.md](docs/cli.md). Notes for agents: [AGENTS.md](AGENTS.md).

## Good to know

**API keys** are kept in memory only. They are never written to the database, to stored requests or to logs. A
provider can have several named keys, each with its own endpoint: `OPENAI_API_KEY` is the key named `default`,
`OPENAI_API_KEY_WORK` is one named `work`, and `OPENAI_BASE_URL_WORK` is its endpoint (the same pattern works with
`ANTHROPIC_`). When a provider has more than one key, you choose keys per model when starting an evaluation, and
each key you select is its own run. That lets you run the same model through two keys and compare them.

**Models and reasoning effort.** [catalog/models.json](catalog/models.json) lists the current models of each
provider, the reasoning efforts they accept, and whether they take `temperature`. It is written by hand from the
providers' documentation, not measured, so edit it when models change. On the Providers page you switch models on
and off and can add model ids that are not listed. Each reasoning effort you select for a model is its own run, so a
model can be compared against itself.

**Request templates** are named sets of extra request parameters that several models can share, for example
`{"max_output_tokens": 25000}`.

**Temperature** is not sent unless a test or your run settings ask for it, because many current models reject it.
If a model does reject it, the run drops it, tries again, and marks the run so you know.

**Where results live.** `~/.strout-eval/strout-eval.sqlite`, so the web UI and the command line agree whichever
folder you start them from. Change it with `--db` or `STROUT_DB`. `STROUT_ADDR` changes the address (default
`127.0.0.1:8787`).

## Writing your own tests

A dataset is a YAML or JSON file. A test is a prompt, a schema, and how to grade the reply:

```yaml
spec_version: "1.0"
name: my-tests
tests:
  - id: order
    input:
      system: Extract the order from the customer's message.
      prompt: Hi, I'd like 12 units of SKU A-4471.
    output_schema:
      type: object
      properties:
        sku: { type: string }
        quantity: { type: integer }
      required: [sku, quantity]
      additionalProperties: false
    grading:
      checks:
        - { type: exact, expected: { sku: "A-4471", quantity: 12 } }
```

Upload it on the Datasets page or with `strout-eval datasets add FILE`. Before spending API calls,
`strout-eval datasets check FILE` grades every test against its own expected answer and tells you which tests are
broken. Tests can also check individual fields with tolerances, assert which tools get called, or hand a field to a
judge model. The whole format is in [docs/dataset-spec.md](docs/dataset-spec.md), and
[datasets/examples/minimal.yaml](datasets/examples/minimal.yaml) shows each feature once.

## What is in this repository

| Path | What |
|---|---|
| `backend/` | The program, in Rust: HTTP API, command line, runner and grader, with results in SQLite |
| `frontend/` | The web UI, in React |
| `datasets/suite/` | The ten built-in datasets |
| `datasets/examples/minimal.yaml` | A small dataset that uses every feature of the format once |
| `catalog/models.json` | The model catalog |
| `spec/dataset.schema.json` | The dataset format as a JSON Schema |
| `tools/` | Generators for the two generated datasets (`strout-keywords`, `strout-limits`) |
| `docs/` | The dataset format, the test suite, the command line |

In the backend, `providers.rs` builds the requests for both APIs and reads their replies, `grader.rs` is the grading
pipeline, `runner.rs` handles concurrency, rate limits and retries, `dataset.rs` loads and validates datasets, and
`cli.rs` is the command line.

## Working on the code

Run `cargo run` in `backend/` and `npm run dev` in `frontend/`, then open http://localhost:5173.

To try a change without an API key, start with `STROUT_MOCK=1`. That adds a mock provider whose models call nothing
and make up their replies. It is off otherwise, and its results say nothing about real models.

## Not built yet

- Datasets as a directory, a zip or JSONL files (single YAML or JSON files only for now).
- Judge calibration runs, and overriding a judge's verdict by hand.
- Re-grading stored replies without calling the model again.
- Cost estimates and confidence intervals.
- A report of the largest value accepted on each limit ladder.
- A generator that derives the rewritten variants of a schema automatically (the ones in the suite are written by hand).

The grading gaps the test suite ran into, such as checking key order or accepting more than one outcome for a test,
are listed in section 6 of [docs/test-suite.md](docs/test-suite.md).
