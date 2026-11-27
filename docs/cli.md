# strout-eval command line

The `strout-eval` binary is both the web server and a CLI. Every CLI command calls the same code the web UI's API
calls and uses the same database, so an evaluation started from the shell shows up in the UI and the other way round.

- Add `--json` to any command for JSON on stdout. Progress and errors go to stderr.
- Exit status: `0` success, `1` error (message on stderr, and `{"error": ...}` on stdout with `--json`),
  `2` a run fell below `--fail-under`, `130` interrupted.
- API keys come from the environment: `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`. Extra named keys:
  `OPENAI_API_KEY_WORK` is the key named `work`, and `OPENAI_BASE_URL_WORK` is its endpoint.
- Database: `--db FILE`, else `$STROUT_DB`, else `~/.strout-eval/strout-eval.sqlite`.
- `STROUT_MOCK=1` adds a mock provider that calls nothing (`mock/mock-strong`, `mock/mock-weak`,
  `mock/mock-reasoning`): a way to try a command or the UI without a key. It is off otherwise.

## Install

```sh
cd frontend && npm install && npm run build   # only needed for the web UI
cd ../backend && cargo install --path .       # puts strout-eval in ~/.cargo/bin
```

Without installing, `cargo run --release -- <command>` from `backend/` does the same.

When strout-eval runs in Docker, use `scripts/strout-eval-docker <command>` instead: it runs the command inside the
container, against the database the web UI uses there. See [docker.md](docker.md).

## Commands

| Command | What it does |
|---|---|
| `strout-eval` or `strout-eval serve [--addr HOST:PORT]` | Start the web UI and HTTP API |
| `strout-eval providers` | Which API keys were found in the environment |
| `strout-eval models [-p PROVIDER]` | The model catalog: efforts each model accepts, its default, whether it takes temperature |
| `strout-eval models enable\|disable PROVIDER MODEL` | Switch a model on or off for the model picker |
| `strout-eval models add PROVIDER MODEL` | Add a model id that is not in the catalog |
| `strout-eval templates` | List request templates |
| `strout-eval templates add -p PROVIDER -n NAME [--params JSON] [-H 'Name: value']... [-m MODEL]...` | Add a template: request parameters, headers, or both |
| `strout-eval templates remove ID` | Remove a template |
| `strout-eval headers` | List the custom HTTP headers of each provider |
| `strout-eval headers set PROVIDER NAME VALUE` | Send a header with every request to a provider |
| `strout-eval headers remove PROVIDER NAME` | Stop sending it |
| `strout-eval datasets` | List datasets |
| `strout-eval datasets show DATASET` | A dataset's tests |
| `strout-eval datasets add FILE` | Validate a YAML or JSON dataset and save it |
| `strout-eval datasets check FILE [--answers FILE]` | Validate a dataset file without saving it and grade answers offline; no model is called |
| `strout-eval run -d DATASET... -m SPEC...` | Run an evaluation and wait for it |
| `strout-eval evals` | List evaluations, newest first, with their names |
| `strout-eval rename ID [NAME]` | Name an evaluation; with no name it goes back to its start time |
| `strout-eval show ID [--full]` | One evaluation: runs, per-test results, failures |
| `strout-eval compare ID... [--basis B] [--by GROUPING]` | Which run is better: coverage, results, latency, tokens, head to head, limits |
| `strout-eval requests ID... [--failed] [--outcome O]... [--test TEXT]` | The provider's request id of every call, to report a problem |
| `strout-eval result RESULT_ID [--part P]` | One trial in detail |
| `strout-eval delete ID` | Delete an evaluation or a single run |
| `strout-eval backup FILE` | Write a complete copy of the database to one file; safe while it is in use |

`DATASET` is a dataset id or name; a name resolves to its newest version.

## Running an evaluation

```sh
strout-eval run -d strout-example \
  -m openai/gpt-6-luna:low,high \
  -m anthropic/claude-haiku-5-5@roomy \
  --judge anthropic/claude-opus-5-5 \
  --trials 3 --json
```

Repeat `-d` to run several datasets together in one evaluation: `-d strout-example -d my-tools`. Their tests are
pooled into each run, and a test is addressed as `<dataset name>/<test id>`, so two datasets can use the same test
ids. Two versions of the same dataset cannot share an evaluation; run them separately and compare.

A model spec is `provider/model[:effort[,effort...]][@template][#key[,key...]]`.

- Each effort becomes its own run, so `:low,high` is two runs of the same model.
- Leave the effort out to use the model's default. An effort the catalog does not list for the model is rejected
  before anything is sent.
- `@template` applies a request template by name. Template parameters are merged first, then the effort.
- `#key` picks a named key; without it the provider's first key is used. Several keys, comma-separated, give one run
  per key, so `openai/gpt-6-luna#default,work` runs the same model under both and puts them side by side.

`--name "Luna vs Haiku, strict tools"` names the evaluation. Without it the evaluation is called
`Run at <date and time it started>`, in local time; the web UI uses the same default. `strout-eval rename` changes
the name later. `evals --json`, `show --json` and `run --json` carry it as `name`.

Options: `--kind` and `--tag` (repeatable) filter tests; `--trials`, `--concurrency`, `--rps`, `--retries`,
`--timeout`, `--max-output-tokens`, `--temperature`; `--non-strict` runs the baseline without schema enforcement;
`--fail-on-unsupported` fails a call instead of dropping a refused `temperature`; `--fail-under RATE` exits `2`
when any run's success rate is below `RATE`.

`run` blocks until every run finishes, printing one progress line to stderr whenever counts change. Ctrl-C stops
new requests, waits for those in flight, and still prints the results so far.

## Output of `run` and `show` with `--json`

```json
{
  "evaluation_id": "grp_6a51c7b7",
  "dataset": "strout-example",
  "runs": [
    {
      "id": "run_7f5f056d00",
      "label": "openai/gpt-6-luna:low@roomy#work",
      "provider": "openai", "model": "gpt-6-luna", "effort": "low", "template": "roomy", "key": "work",
      "request_params": {"max_output_tokens": 25000, "reasoning": {"effort": "low"}},
      "status": "completed",
      "calls": 15,
      "summary": {
        "done": 15, "success": 13, "success_rate": 0.87,
        "acceptance_rate": 1.0, "conformance_rate": 0.93, "mean_score": 0.9,
        "outcomes": {"pass": 12, "wrong_answer": 2, "truncated": 1},
        "latency_warm_p50": 586, "latency_warm_p95": 811, "latency_cold_p50": 1694,
        "input_tokens": 3100, "output_tokens": 1026,
        "dropped_params": ["temperature"]
      }
    }
  ],
  "tests": [
    {
      "test_id": "strout-example/order-extract/no-bounds", "dataset": "strout-example",
      "kind": "task", "family": "order-extract", "variant": "no-bounds",
      "expected_outcome": "pass",
      "results": {"run_7f5f056d00": {"success": 1, "trials": 2, "outcomes": {"pass": 1, "wrong_answer": 1}}}
    }
  ],
  "failures": [
    {"result_id": 23, "test_id": "strout-example/order-extract/no-bounds", "run_id": "run_7f5f056d00",
     "run": "openai/gpt-6-luna:low@roomy#work", "trial": 1, "outcome": "wrong_answer", "expected_outcome": "pass"}
  ]
}
```

- `success` counts trials whose outcome equals the test's `expected_outcome`. A test that expects `truncated`
  succeeds when the provider reports truncation.
- Outcomes, in pipeline order: `schema_rejected`, `api_error`, `refusal`, `truncated`, `invalid_json`,
  `schema_violation`, `constraint_violation`, `wrong_answer`, `pass`. See `docs/dataset-spec.md` section 7.1.
- `acceptance_rate`: share of calls the provider did not reject. `conformance_rate`: of those, share whose output
  matched the schema that was sent.
- `test_id` is `<dataset name>/<test id>`; `dataset` gives the first part on its own. The top-level `dataset` lists
  every dataset in the evaluation, comma-separated.
- `trial` is zero-based in JSON and one-based in tables.
- `show ID --full` adds `each` under every result: the individual trials with their result ids, outcomes and latency.

## Comparing runs

```sh
strout-eval compare grp_XXXX                    # the runs of one evaluation
strout-eval compare run_AAAA run_BBBB           # any runs, also from different evaluations
strout-eval compare grp_XXXX --by feature       # plus success and coverage per feature tag
strout-eval compare grp_XXXX --basis all --json
```

`--basis` decides which tests count for results, latency and tokens:

| Basis | Counts | Use it for |
|---|---|---|
| `all` | Every test each run was given | The raw totals. Unfair for speed when one run was refused schemas another answered: it never timed them |
| `answered` | Tests where every run got an answer from the model | Comparing like for like |
| `passed` | Tests every run passed on every trial | Speed and tokens at equal quality |
| `auto` (default) | `answered` when the runs did not all answer the same tests, else `all` | |

Coverage (tests answered, schemas rejected, limits) always counts every test, whatever the basis.

With `--json` the command prints what the Overview tab of the web UI draws:

- `basis`, and `counts` of tests under each basis.
- `coverage[]`, one per run: `tests`, `answered`, `answered_share`, `rejected`, `only` (answered by this run alone).
- `stats[]`, one per run, over the basis: `success`, `conformant`, `clean` of `tests` passing every trial, latency
  `p50` `p90` `p99` `cold_p50` `warm_p50` in ms over answered calls, tokens per answered call
  (`output_per_call`, `output_p50` `output_p90` `output_p99`, and the same for `input`), `tokens`, `outcomes`, `run_ms`.
- `pairs[]`: for runs `a` and `b` (indexes into `runs`), tests where `a_better` / `b_better` / `both_pass` /
  `both_fail` / `mixed`, the two-sided sign test `p_value` of that split, tests where `a_faster` / `b_faster` by
  median latency, and `latency_ratio`, the median over tests of a's latency divided by b's.
- `time`: the run cut into `n` equal windows of elapsed time, with `calls`, `answered`, `p50` `p90` `p99` and token
  sums per window and run. Time counts from each run's own start.
- `breakdown.success` and `breakdown.coverage`, each by `dataset`, `kind` and tag family: `rates[]` per run, the
  `gap` between best and worst, widest gap first.
- `limits[]`: per limit, the `rungs` tried and per run the `best` value that passed every trial and the outcome of
  each rung.

Percentiles are nearest-rank. A window of the timeline holds few calls, so its p99 is close to its slowest call.

## Custom headers

```sh
strout-eval headers set anthropic anthropic-version 2026-10-21
strout-eval headers set openai X-Gateway-Token '${GATEWAY_TOKEN}'      # read from the environment when sending
strout-eval templates add -p anthropic -n beta -H 'anthropic-beta: some-flag'
strout-eval run -d strout-example -m anthropic/claude-haiku-5-5 -m anthropic/claude-haiku-5-5@beta
```

A provider's headers go out with every request to it, including judge calls. A template's headers go out only with
runs that use the template and replace a provider header of the same name; a custom header also replaces a default
of the same name, such as `anthropic-version`. `Authorization`, `x-api-key` and the content headers cannot be set.

Values are stored as typed and appear in each run's configuration and in the stored request of every call. For a
secret, write `${NAME}`: it is filled in from the environment of the process that sends the request and is never
stored. A run is refused before its first call if a name it needs is not set.

## Looking at one trial

```sh
strout-eval result 23 --part verdict     # outcome, stage-by-stage grading, failed checks
strout-eval result 23 --part output      # parsed output, tool calls, raw text
strout-eval result 23 --part test        # the test as it was sent: input, schema, tools, grading
strout-eval result 23 --part request     # request body (the API key is never stored)
strout-eval result 23 --part response    # raw provider response
```

`--part` always prints JSON. Without it, `--json` prints everything at once.

### Request ids

Every result keeps the id the provider gave the request: the `x-request-id` response header from OpenAI, the
`request-id` response header from Anthropic. It is what their support asks for when they look into a request.

- `strout-eval requests ID` lists the ids of a whole evaluation (`grp_...`) or of chosen runs (`run_...`), one row
  per trial. `--failed` keeps the trials that did not succeed, `--outcome api_error` (repeatable) keeps those
  outcomes, `--test TEXT` keeps tests whose id contains the text. With `--json` each row has `result_id`, `test_id`,
  `run_id`, `provider`, `model`, `effort`, `template`, `key`, `trial`, `outcome`, `success`, `http_status`,
  `latency_ms`, `finished_at`, `error`, `request_id`, `client_request_id` and `earlier_attempts`.
- `strout-eval result ID` prints it, and `--part verdict` returns `request_id`.
- `show` lists it next to every failed trial, as `request_id` under `failures` with `--json`.
- Requests to OpenAI also carry an `X-Client-Request-Id` header with an id made by strout-eval, kept as
  `client_request_id`. OpenAI can look a request up by it even when no response came back, as after a timeout.
  Set that header yourself under custom headers and strout-eval leaves it alone.
- When a trial took more than one request, because a call was retried or a parameter was refused,
  `earlier_attempts` lists the status and ids of the requests that were not kept.
- `request_id` is null when no response came back (a timeout or a network error), for results stored before
  strout-eval kept ids, and for the mock provider. For OpenAI, use `client_request_id` in that case.

## Checking a dataset before you run it

`strout-eval datasets check FILE` loads the file, reports lint errors and warnings, and then grades every test
against **its own known-good answer** with the real grading pipeline. No model is called and nothing is saved.

The answer comes from the test's `metadata.example` (`{output: <JSON>}`, `{tool_calls: [{name, arguments}]}`, or
`{text: "<raw reply>"}`), and otherwise from the checks themselves: the `expected` value of an un-pathed `exact` or
`fields` check, and the expected calls of a `tool_calls` check when each lists its arguments. A test whose own answer
does not produce its `expected_outcome` is a broken test: the command lists it with the first reason and exits with
status 1. Tests that expect `schema_rejected`, `refusal` or `truncated` are decided by a provider and are reported as
not graded.

`--answers FILE` grades recorded answers instead: a JSON object `{"<test id>": {"output": ...}}` with the same answer
shapes, plus an optional `"class"` of `refusal`, `truncated`, `schema_rejected` or `api_error`. This is how you check
a dataset against answers written by a person or by another model before spending API calls on it.
