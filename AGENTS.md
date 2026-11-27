# Working with strout-eval

strout-eval evaluates how model APIs handle structured outputs (JSON-schema outputs and strict tool calls).

Use the CLI. It shares its database with the web UI, so what you run is visible there too.

```sh
strout-eval models --json                       # models, the efforts each accepts, whether it takes temperature
strout-eval datasets --json                     # datasets; `datasets show NAME` lists tests
strout-eval datasets check FILE --json          # lint a dataset file and grade its own example answers, offline
strout-eval run -d strout-example -m openai/gpt-6-luna:low,high -m anthropic/claude-haiku-5-5 --json
strout-eval show grp_XXXX --json                # runs, per-test results, failures (with result ids)
strout-eval compare grp_XXXX --json             # which run is better: coverage, results, latency, tokens, head to head
strout-eval result 23 --part verdict            # why one trial got its outcome
strout-eval requests grp_XXXX --failed --json   # provider request ids of the failed calls, to report a problem
```

- If strout-eval runs in Docker here (`docker compose ps` lists a `strout-eval` service), the data is in a Docker
  volume and a `strout-eval` installed on the machine would read a different, probably empty, database. Call
  `scripts/strout-eval-docker` instead, with the same arguments. It runs the command inside the container.
  File arguments must be paths inside this repository, relative to its root. See `docs/docker.md`.
- Model spec: `provider/model[:effort[,effort...]][@template][#key[,key...]]`. Each effort and each key is a separate run.
- Repeat `-d` to run several datasets in one evaluation. Test ids in results are `<dataset name>/<test id>`.
- `run` blocks until done. JSON goes to stdout; progress and errors go to stderr. Exit `1` means the command failed,
  `2` means a run was below `--fail-under`.
- To check a command without spending tokens, set `STROUT_MOCK=1`: it adds `mock/mock-strong`, `mock/mock-weak` and
  `mock/mock-reasoning`, which call nothing and need no key. Their results say nothing about real models.
- When comparing runs, read `compare`, not the per-run totals of `show`. It measures results, latency and tokens on
  the tests every run answered (`--basis answered`, the default when the runs differ in what they answered) and
  reports coverage separately over every test. A run that was refused the hard schemas looks fast on raw totals.
- To report a request to a provider, quote its `request_id` (`x-request-id` from OpenAI, `request-id` from
  Anthropic). `requests` lists them for a whole evaluation, with the ids of retried calls under
  `earlier_attempts`. When `request_id` is null because no response came back, OpenAI requests still have a
  `client_request_id`, which was sent as `X-Client-Request-Id`.
- Keys come from `OPENAI_API_KEY` and `ANTHROPIC_API_KEY`. Do not print them or write them to files.
- Custom HTTP headers: `strout-eval headers set PROVIDER NAME VALUE`, or `-H 'Name: value'` on a template. Put
  secrets in the environment and refer to them as `${NAME}`; header values are stored as typed.
- A real run spends the user's API credit: calls = tests x trials x runs. Check the count with a small `--trials`
  and `--kind`/`--tag` filter first.

Reference: `docs/cli.md` (commands and JSON shapes), `docs/dataset-spec.md` (dataset format and outcomes),
`catalog/models.json` (what each model accepts; hand-maintained from provider docs).

Building: `cargo build` in `backend/`, `npm run build` in `frontend/`. Tests: `cargo test` in `backend/`.
