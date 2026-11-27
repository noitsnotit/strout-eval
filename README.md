# strout-eval

Evaluate how API providers handle structured outputs: final-output JSON schemas and strict tool schemas.
Schemas are sent exactly as the dataset writes them; every call is graded into one outcome along a fixed pipeline
(`schema_rejected` → `api_error` → `refusal` → `truncated` → `invalid_json` → `schema_violation` →
`constraint_violation` → `wrong_answer` → `pass`).

Providers: OpenAI Responses API and Anthropic Messages API.

## Run it

Needs Rust (https://rustup.rs) and Node 20+.

```sh
cd frontend && npm install && npm run build     # builds the web UI
cd ../backend && cargo install --path .         # puts `strout-eval` in ~/.cargo/bin
strout-eval                                     # web UI at http://127.0.0.1:8787
```

The same binary is a CLI that shares the UI's database, which is the easiest way for scripts and agents to start
evaluations and read results. See [docs/cli.md](docs/cli.md).

```sh
strout-eval run -d strout-example -m openai/gpt-6-luna:low,high -m anthropic/claude-haiku-5-5
strout-eval show grp_XXXX --json
```

For UI work, run `cargo run` in `backend/` and `npm run dev` in `frontend/`, then open http://localhost:5173.

**Datasets.** Upload as many as you like on the Datasets page. When starting an evaluation you tick one or several;
their tests are pooled into each run and the results stay grouped by dataset, with a success rate per dataset and
model. The format is in [docs/dataset-spec.md](docs/dataset-spec.md).

**Models.** `catalog/models.json` lists the current models of each provider with the reasoning efforts they accept
and whether they take `temperature`. It is written by hand from the providers' documentation, not measured; edit it
and rebuild when models change. On the Providers page you switch models on or off and can add ids that are not
listed. When starting an evaluation you tick models and choose reasoning efforts per model; each effort is its own run.

**Request templates.** Named sets of provider-native request parameters that several models can share, for example
`{"max_output_tokens": 25000}`. A run's request is: the test, then the template, then the reasoning effort.

**API keys.** Add them on the Providers page, or set them in the environment before starting. A provider can hold
several named keys, each with its own base URL: `OPENAI_API_KEY` is the key named `default`, `OPENAI_API_KEY_WORK`
one named `work`, and `OPENAI_BASE_URL_WORK` its endpoint (same pattern with `ANTHROPIC_`). Keys stay in memory; they
are never written to the database or to stored requests. Runs record the key's name. When a provider has more than
one key, each ticked model gets a Key row next to its reasoning efforts: every key you select there is its own run,
so the same model can be run under two keys (two organisations, a gateway and the public endpoint) and compared.

**Temperature.** Not sent unless a test or the run settings ask for it. For models the catalog says refuse it, it is
left out up front and the run is marked. For other models that reject it, the runner drops it, retries and marks the
run; this can be switched to "fail the call".

**Database.** `~/.strout-eval/strout-eval.sqlite` by default, so the server and the CLI agree from any folder.
Override with `--db` or `STROUT_DB`. Other variables: `STROUT_ADDR` (default `127.0.0.1:8787`), `STROUT_FRONTEND`
(where the built UI is).

## Test suite

Ten datasets ship with the program and appear under Datasets on first start. Tick the ones to run.

| Dataset | Tests | Question |
|---|---|---|
| `strout-keywords` | 437 | Which JSON Schema keywords and schema shapes work natively, in final outputs and in tool parameters? |
| `strout-limits` | 132 | Where is each size limit: depth, properties, enums, optionals, unions, tools, names, bytes, output volume? |
| `strout-spellings` | 68 | One task, several schema spellings: what does each workaround cost? |
| `strout-documents` | 26 | Business documents into records |
| `strout-records` | 19 | Messy human text into records |
| `strout-transform` | 41 | Classification, entities, deduplication, normalisation, conversion |
| `strout-reasoning` | 38 | Reasoning and generation into a schema |
| `strout-tools` | 93 | Function calling: selection, abstention, argument fidelity, composition |
| `strout-robustness` | 85 | Tail cases with a right answer |
| `strout-observe` | 29 | Cases where the right behaviour is debatable; not an accuracy number |

Every test carries a known-good answer and passes its own grading offline (`strout-eval datasets check FILE`).
The suite has not been run against the real APIs yet. [`docs/test-suite.md`](docs/test-suite.md) has the details,
including what to set when running the two large probe datasets (`--timeout 240`).

## Layout

| Path | What |
|---|---|
| `docs/dataset-spec.md` | Dataset format specification |
| `spec/dataset.schema.json` | JSON Schema for dataset files (also compiled into the backend) |
| `datasets/examples/minimal.yaml` | Example dataset: one test per feature of the format |
| `datasets/suite/` | The test suite: ten datasets, 968 tests, loaded on first start |
| `docs/test-suite.md` | What the suite covers, how to run it, how it was verified, what it leaves out |
| `tools/gen_keywords.py`, `tools/gen_limits.py` | Generators for the two generated suite datasets |
| `catalog/models.json` | Model catalog: efforts and temperature rules per model |
| `docs/cli.md` | Command-line reference and JSON output shapes |
| `backend/src/cli.rs` | The CLI |
| `backend/src/dataset.rs` | Load, validate, merge defaults, resolve references, hash |
| `backend/src/providers.rs` | Request builders and response parsers for both APIs |
| `backend/src/grader.rs` | Grading pipeline: parse, schema, constraints, checks, judge |
| `backend/src/runner.rs` | Concurrency, rate limit, retries, cancellation |
| `backend/src/mock.rs` | Mock provider for development: calls nothing, off unless `STROUT_MOCK=1` |
| `backend/src/main.rs` | HTTP API and SQLite storage |
| `frontend/src` | React UI |

## Not built yet

Parts of the dataset spec the backend does not implement yet: directory / zip / JSONL datasets, judge calibration
runs, human override of judge verdicts, re-grading stored outputs without calling the model again, cost estimates,
confidence intervals, the limit-ladder report, and the variant generator. Grading gaps the test suite ran into
are listed in section 6 of `docs/test-suite.md`.
