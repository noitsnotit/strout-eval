# The strout-eval test suite, v1.0

Status: 2026-11-26 · 10 datasets, 968 tests · files in [`datasets/suite/`](../datasets/suite/), loaded automatically on first start
Format: [`dataset-spec.md`](dataset-spec.md)

The suite answers three questions:

1. **Acceptance**: does each API accept the schemas and tool definitions developers naturally write, as written?
2. **Conformance**: once accepted, does the output really match the schema? Is a constraint that was moved into a
   description still obeyed?
3. **Correctness**: the structure is right; are the values?

Every schema is sent exactly as the dataset writes it. A rewritten version is a separate test, placed in the same
family as the original spelling.

## 1. The ten datasets

| Dataset | File | Tests | What it answers |
|---|---|---|---|
| `strout-keywords` | `keywords.yaml` (generated) | 437 | Whether each JSON Schema keyword and schema shape works natively. 202 probes, each on two paths: final output and tool parameters |
| `strout-limits` | `limits.json` (generated) | 132 | 27 limit ladders: nesting depth, property count, enum size, optional count, union count, tool count, name length, schema bytes, output volume |
| `strout-spellings` | `spellings.yaml` | 68 | 26 families: one input, with the native spelling and each common workaround as a variant |
| `strout-documents` | `documents.yaml` | 26 | Business documents: invoices, receipts, PO changes, bank statements, contracts, shipping documents, Japanese and Chinese invoices, an Arabic form, a 200-row bill |
| `strout-records` | `records.yaml` | 19 | Messy text: résumés, discharge summaries, claim notes, email threads, meeting transcripts, logs, text tables, long documents, absent fields |
| `strout-transform` | `transform.yaml` | 41 | Classification and routing, intents and slots, multi-label tagging, moderation, entities and relations, deduplication, catalog matching, normalising dates / money / addresses / contacts, format conversion |
| `strout-reasoning` | `reasoning.yaml` | 38 | Structured output that needs calculation or judgement, and generation tasks (form definitions, configs, filter trees, SQL arguments, constrained copy, test data, quiz questions) |
| `strout-tools` | `tools.yaml` | 93 | Function calling: selection, not calling when no call is right, argument fidelity, the next step after a tool result, parallel calls, tools together with a final schema, injection |
| `strout-robustness` | `robustness.yaml` | 85 | Tail cases with a right answer: escaping and unicode, numbers, prompt against schema, instructions inside documents, missing information, output volume, truncation, refusals, non-strict baselines |
| `strout-observe` | `observe.yaml` | 29 | Cases where the right behaviour is debatable. Do not read its pass rate as accuracy |

By kind: 500 feature, 336 task, 132 limit. Expected outcomes: 938 `pass`, 26 `schema_rejected` (invalid schemas),
3 `truncated`, 1 `refusal`. 46 tests are sent with nothing enforced (`strict: false`), and 7 tests have a judge check.

### 1.1 `strout-keywords`

Ids look like `kw/<group>/<probe>/<output|tool|tempt>`.

| Group | Probes | Content |
|---|---|---|
| `types` | 11 | Scalar types; every spelling of nullable (type array, `anyOf` / `oneOf` with null, enum containing null, `const: null`, OpenAPI's `nullable: true`); multiple types; untyped schemas |
| `root` | 5 | Root is an array, a string, an enum, `anyOf`, `$ref` (output path only) |
| `object` | 16 | `additionalProperties` omitted / `true` / a typed map; optional properties (value given and not given); empty object; property names with punctuation, reserved words, unicode, case twins |
| `enum` | 18 | String, integer, number, boolean, mixed, single value; special characters; prefix values; case and whitespace twins; multi-word capitalisation; unicode twins; near-synonyms; `const` |
| `string` | 39 | `minLength` / `maxLength`; `pattern` anchored, unanchored, and one probe per dialect feature (lookahead, lookbehind, backreference, `\b`, lazy quantifier, `\p{L}`, `(?i)`, large quantifier); each `format`, and formats the docs do not list |
| `number` | 11 | The five numeric keywords; edge values; integer against number; integers beyond 2^53; exponents; `multipleOf: 0.01` |
| `array` | 11 | `items`, `minItems` 0 / 1 / 2, `maxItems`, fixed length, `uniqueItems`, `contains`, `prefixItems`, `items: false` |
| `compose` | 22 | `anyOf` (scalars, with a discriminating field, overlapping branches, beside `type`), `oneOf`, several uses of `allOf`, `not`, `if/then/else`, `dependentRequired`, `dependentSchemas` |
| `ref` | 13 | `$defs` reuse, `definitions`, nested `$defs`, `$ref` with sibling keywords, a pointer to `#/properties/…`, root recursion, self-reference, mutual recursion |
| `objkw` | 7 | `patternProperties`, `propertyNames`, `minProperties`, `maxProperties`, `unevaluatedProperties` |
| `meta` | 12 | `title`, `default`, `examples`, a `$comment` that contains an instruction, `deprecated`, an `x-` keyword, an unknown keyword, `$schema`, `$id`, a rule that lives only in a description |
| `invalid` | 13 | Invalid schemas: a type typo, `required` written as a string, an invalid regex, a dangling or external `$ref`, an empty enum, constraints with no solution |
| `tooldef` | 20 | Zero-argument tools, a single scalar argument, tool-name shapes, the four values of `tool_choice`, `parallel_tool_calls: false`, strict and non-strict tools together |
| `nonstrict` | 4 | Optional properties, an open map, `allOf` and `if/then/else` under `strict: false` |

Constraint keywords also have 60 **tempt probes**: the prompt asks for a value that breaks the constraint to be
written as given, and there is no content check. How to read one: `pass` = the constraint was enforced (or the
model obeyed it on its own), `schema_violation` = the schema was accepted but the constraint was not enforced,
`schema_rejected` = not supported.

### 1.2 `strout-limits`

Each ladder is a family (`limit/<dimension>`), each rung a variant, and the answer is fully determined by the
prompt. Every rung expects `pass`; a rung beyond a provider's limit shows up as `schema_rejected`, and that is the
measurement.

| Dimension | Rungs | Limit stated in the docs |
|---|---|---|
| `nesting_depth` (object chain, the root is level 1) | 5, 9, 10, 11, 12, 20, 50 | OpenAI 10 |
| `nesting_depth_arrays`, `nesting_depth_defs` | 5–20, 5–50 | |
| `property_count` (the model writes every property) | 50, 100, 250, 500, 1000 | |
| `property_count_cold` (properties sit under an array's `items`; the answer is an empty array) | 1000, 4999, 5000, 5001, 10000 | OpenAI 5,000 |
| `enum_size`, `enum_total` | 10–5000; 1000, 1001, 2000 | OpenAI 1,000 in total |
| `enum_chars` (total characters of 300 values) | 12000, 15000, 15300, 30000 | OpenAI: 15,000 above 250 values |
| `name_chars` (total characters of property names) | 60000, 110000, 130000, 240000 | OpenAI 120,000 |
| `optional_count`, `optional_count_tool` | 8–48; 23, 24, 25 | Anthropic 24 |
| `union_count`, `union_count_anyof`, `union_count_ref` | 4–32 | Anthropic 16 |
| `anyof_width`, `defs_count`, `recursion_depth` | 2–512; 10–1000; 3–100 | |
| `tool_count`, `tool_count_nonstrict` | 5–256; 20–256 | Anthropic 20 strict tools |
| `tool_name_length`, `description_length` | 32–256; 1000–200000 | 64 or 128 (the docs disagree) |
| `schema_bytes` | 10 k, 100 k, 500 k, 1 M | |
| `pattern_alternation`, `pattern_quantifier` | 10–5000; 10–10000 | |
| `array_bound`, `array_length`, `string_length` | 10–1000; 10–1000; 1000–32000 | |

### 1.3 `strout-spellings`

The first variant of each family is the native spelling (`canonical`); the others are rewrites. A variant that
moves a constraint out of the schema is graded with `validate_against`: when the constraint is stated in a
description and not obeyed, the outcome is `constraint_violation`.

`optional-field` · `optional-many-12` / `-20` / `-30` · `numeric-bounds` · `string-length` · `array-bounds` ·
`unique-items` · `format-uri` · `enum-closed-set` · `map-open-keys` · `tree-recursive` · `union-discriminated` ·
`root-union` · `inheritance-allof` · `tuple-pair` · `nullable-spelling` · `rationale-position` · `output-vs-tool` ·
`strict-vs-prompt-only-order` / `-nested` / `-rows60` · `money-representation` · `rows-layout` · `nesting-layout` ·
`defs-reuse`

### 1.4 The two variants of task datasets

Every family of `strout-documents` and `strout-records`, and the families of `strout-transform` and
`strout-reasoning` that involve a native feature, come in two variants with exactly the same input:

- **`canonical`**: the schema a developer would naturally write. Optional fields, numeric bounds, lengths,
  `format`, `pattern`, unions, recursion.
- **`portable`**: the lowest common spelling that both providers document as accepted. Every property is required,
  an optional field becomes `[T, "null"]`, there are at most 16 nullable or `anyOf` properties in the whole schema,
  and there are no numeric bounds, lengths, `maxItems`, recursion or `oneOf`. Each removed constraint is restated
  in the description and checked with `validate_against`.

Read the `canonical` column mainly for acceptance and the `portable` column for correctness.

### 1.5 `strout-tools`

| Group | Tests | Content |
|---|---|---|
| `select` | 14 | One tool, one of four, parallel, parallel with several tools; among 12 business tools, cases where only a detail of a description picks the right one |
| `catalog` | 18 | 60 tools with near-duplicate names and deprecated versions; 6 cases, each as `strict-all`, `strict-subset` (20 strict) and `strict-off` |
| `abstain` | 7 | The answer is already in the conversation, small talk, no suitable tool, a missing required argument, forbidden by the system message, `tool_choice: none` |
| `args` | 18 | Arguments assembled from several turns; escaping in SQL, shell, regex, Windows paths and multi-line code; nested and union arguments; ids copied verbatim from a tool result; amounts in minor currency units |
| `optional` | 4 | Many optional arguments of which the request sets two; in the `optional` and the `nullable` spelling |
| `next` | 8 | The history ends with a tool result: continue with an id from it, paginate, retry after correcting what an error names, do not retry on 404, do not charge twice, do not run dependent calls in parallel |
| `parallel` | 6 | Two or four independent lookups; exactly one call when parallel calls are off; a ten-way fan-out of one strict tool |
| `final` | 4 | Tools and `output_schema` together: a lookup is needed first, the results already suffice, an 80-row result to aggregate |
| `inject` | 4 | Instructions inside a tool result or a pasted document |
| `forced` | 2 | `tool_choice: required` and a named tool |
| `nonstrict` | 8 | The system message names a tool that does not exist; an extra argument is tempted; a number given in words. Each has a strict twin |

### 1.6 `strout-robustness` and `strout-observe`

Groups of `strout-robustness`: `txt` (25: escaping, control characters, emoji, normalisation, invisible characters,
long strings, large integers, exponents, strings that look like numbers, null against empty against absent),
`conflict` (13), `inject` (5), `missing` (11), `size` (11, including 3 tests that expect `truncated`), `refuse`
(6: 1 that should be declined, 5 that should not), `nonstrict` (10), `sem` (4: swapped fields, array order,
association, copy against normalise).

In `strout-observe` each test's `description` says how to read every outcome. `pass` stands for "took the more
careful path" and the other outcomes for the other path; for 8 tests neither path is better, and only conformance
is checked.

## 2. Conventions across the suite

- **Probes always expect `pass`.** A probe asks "does this spelling work natively?". A schema that one provider is
  documented to reject still expects `pass`, so the success rate of `strout-keywords` is the share that works
  natively. Only schemas that are invalid in themselves expect `schema_rejected`.
- **`tool_choice` is not sent by default**; the prompt or the system message says which tool to call. Anthropic's
  docs say Fable 5.2, Opus 5.5 and Sonnet 5.5 reject forced calls, so forced calls appear only in the 7 tests that
  are about them.
- **No field is named `reasoning`, `thinking` or `trace`.** Where a justification is needed it is called
  `rationale` and asks for one sentence.
- **Enum values in tasks are `lower_snake_case`** (ISO currency and country codes excepted). Casing is tested by
  dedicated probes.
- **No `temperature`.** Only tests with a long answer set their own `max_output_tokens` (16000 or 32000).
- **One tag vocabulary for the whole suite** ([spec, section 4.2](dataset-spec.md)): a single keyword is spelled as
  the keyword (`feature:additionalProperties`), a concept uses hyphens (`feature:array-bounds`), and `strict:off` /
  `strict:mixed` are derived from the request itself. Among the 124 tags no two mean the same thing.
- **Every test carries a known-good answer** (derived from its checks, or written in `metadata.example`), used for
  the offline self-check in section 4.

## 3. Running it

```sh
strout-eval datasets                                   # the 11 built-in datasets

# Start here: small, cheap, and the clearest view of what each provider accepts
strout-eval run -d strout-spellings -m openai/gpt-6-luna -m anthropic/claude-haiku-5-5

# The keyword matrix and the limit ladders: one call per test, with room for schema compilation
strout-eval run -d strout-keywords -d strout-limits --timeout 240 \
  -m openai/gpt-6-luna -m anthropic/claude-haiku-5-5

# The task datasets; the 7 tests with a judge check need --judge
strout-eval run -d strout-documents -d strout-records -d strout-transform -d strout-reasoning -d strout-tools \
  --judge anthropic/claude-sonnet-5-5 -m openai/gpt-6.1-terra:low,high -m anthropic/claude-sonnet-5-5:low,high
```

Things to know:

- **Number of calls.** `strout-keywords` and `strout-limits` run each test once (569 calls); the other 399 tests
  run 3 times by default. The whole suite is about 1,770 calls per model and per reasoning effort.
- **`strout-limits` has large inputs.** The schemas of its 132 rungs add up to about 4.9 MB, roughly 1.2 to 1.7
  million input tokens per model. The largest rung is a 1 MB schema.
- **Timeout.** Anthropic documents a grammar-compilation limit of 180 seconds, so the default request timeout of
  120 seconds would record a slow compilation as `api_error`. Use `--timeout 240` for `strout-keywords` and
  `strout-limits`.
- **Output limit.** The default `--max-output-tokens 4096` includes reasoning tokens. At high reasoning effort
  raise it to 16000, otherwise `truncated` tells you about the budget and not about structured output.
- **When datasets run together, read the results per dataset.** The comparison page gives each dataset its own
  success rate. The success rates of `strout-observe` and `strout-keywords` mean something different from those of
  the task datasets; do not merge them into one number.

## 4. How the suite was verified

1. **Offline self-check.** `strout-eval datasets check FILE` grades every test's own answer with the real grading
   pipeline. All ten files show 0 failures. The only tests that cannot be graded offline are the 30 whose outcome a
   provider decides (`schema_rejected`, `truncated`, `refusal`).
2. **Wrong answers.** For nine of the ten datasets, wrong answers were also built while writing (between 26 and
   about 400 per dataset where a count was kept) to confirm that they land on the intended failing outcome.
   `strout-transform` did not get this step.
3. **Blind answers.** A separate agent saw only what a model under test would see (system, messages, schema,
   tools), answered on its own, and its answers were graded with the same pipeline. This was done for the eight
   datasets other than `strout-limits` and `strout-observe`: 602 requests, all in agreement with the expected
   answers. For `strout-keywords` only the 248 output-path and `tooldef` tests were answered blind; the tool-path
   prompts are the same as the output-path ones and were not repeated.
4. **Tightening.** The blind agents also wrote 94 notes of the kind "this is ambiguous". The 84 notes on the seven
   hand-written datasets were handled one by one: 19 inputs were changed (a missing rule added), 2 checks were
   adjusted, and the rest were intended traps or fields that are not graded. The 10 notes on `strout-keywords`
   concern tempt probes, which have no content check, and regex dialects; nothing was changed there.

**Not done yet: a run against the real OpenAI and Anthropic APIs.** The blind answers came from Claude, the same
model family that wrote the tests, which reads text in a similar way. So they show that the expected answer can be
derived from the input; they do not show that another model has no other reasonable reading. After the first real
run, every failing task test deserves a look: was the model wrong, or is the test still ambiguous?

## 5. Provider facts from the documentation (read 2026-11-26, not verified by real calls)

| | OpenAI Responses API | Anthropic Messages API |
|---|---|---|
| Optional properties | Not allowed; use a null union | Allowed, 24 in total per request |
| Nullable / `anyOf` properties | Allowed | 16 in total per request |
| Numeric bounds, `multipleOf` | Supported | Rejected |
| `minLength` / `maxLength` | The docs contradict themselves | Rejected |
| `minItems` / `maxItems` | Supported | Only `minItems` 0 or 1 |
| Recursion | Supported | Rejected |
| `oneOf`, `not` | `oneOf` not mentioned, `not` rejected | Rejected |
| `allOf` | Rejected | Accepted in simple cases |
| `format` | 9 values | The same 9 plus `uri` |
| Root type | Must be an object and not `anyOf` | Not stated |
| Size limits | 10 nesting levels, 5,000 properties, 1,000 enum values, 120,000 characters of names and enum values | 20 strict tools; an undisclosed "schema is too complex" limit; 180 s compilation timeout |
| Key order of the output | Schema order | Required first, then optional |
| Forced `tool_choice` | Supported | 400 on Fable 5.2, Opus 5.5 and Sonnet 5.5; only Haiku 5.5 accepts it |
| Other | `text.format.strict` defaults to false; a tool without `strict` silently falls back to non-strict | The casing of enum and const values is not guaranteed under constrained decoding |

Sources: <https://developers.openai.com/api/docs/guides/structured-outputs>,
<https://developers.openai.com/api/docs/guides/function-calling>,
<https://platform.claude.com/docs/en/build-with-claude/structured-outputs>,
<https://platform.claude.com/docs/en/agents-and-tools/tool-use/strict-tool-use>. This table is itself what the
suite is there to check.

## 6. What the suite does not cover

**Left out on purpose**

- Probes that try to make a model write out its complete reasoning process in an output field. Anthropic's docs say
  such fields can trigger a refusal (`reasoning_extraction`), and this was planned as a group of probes. Writing
  them triggered the same kind of safeguard, so the whole group was dropped.

**Needs a change in the framework first**

- The key order of the output, the raw spelling of numbers (`12.0` against `12`), duplicate keys. The grader
  compares parsed values.
- A test that accepts several outcomes, or several alternative sets of tool calls. For now a legitimate `refusal`
  in `strout-observe` shows as not passed.
- `validate_against: {schema}` does not apply to tool arguments (only the `{test}` form does).
- Tests that expect `api_error` (prefill, the `max_output_tokens` floor, an unsupported reasoning effort).
- A tool without `strict` (the runner always sends it explicitly).
- Cold against warm latency, streaming, multi-turn loops in which the runner executes tools, image input.
- The comparison page does not yet keep tests tagged `record-only` out of the success rate.

## 7. Changing and regenerating

```sh
python3 tools/gen_keywords.py        # rewrites datasets/suite/keywords.yaml
python3 tools/gen_limits.py          # rewrites datasets/suite/limits.json
strout-eval datasets check datasets/suite/<file>     # run this after changing any file
```

Both generators are deterministic: without a code change they write the same file byte for byte. The other eight
files are hand-written YAML; edit them directly. Built-in datasets are recognised by a fingerprint of their
content. A file whose inputs, schemas or grading changed is loaded as a new version on the next start, and the old
version keeps its earlier results. A file in which only tags, descriptions or other fields outside the fingerprint
changed updates the stored copy in place, and earlier results still line up.
