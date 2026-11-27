# strout-eval 数据集格式规范 v1.0

状态：草案 · 2026-11-26
机器可读定义：[`spec/dataset.schema.json`](../spec/dataset.schema.json)
完整示例：[`datasets/examples/minimal.yaml`](../datasets/examples/minimal.yaml)

## 1. 设计原则

1. **Raw。** 测试里写的 schema 和 tool 定义原样发给 provider，runner 不做任何改写。"改写后的版本"是数据集里独立的测试（变体），用 `family` 串起来。
2. **数据集描述"测什么、怎么判"。** 输入、schema、期望结果、judge 评分标准都在数据集里，随它一起版本化。**跑谁**（provider、model、API key、judge 用哪个模型、并发、RPS）属于 run 配置，不在数据集里。
3. **纯数据。** v1 没有自定义代码评分器，数据集可以安全地上传和分享。
4. **生成与评分分离。** 每个测试有两个哈希（§10）。改评分规则不需要重新调用模型。

## 2. 文件形态

**单文件**：`.yaml` / `.yml` / `.json`，结构见 §3。

**目录**（打成 zip 上传）：

```
my-dataset/
  dataset.yaml          # 顶层结构，tests 可省略
  tests/
    limits.jsonl        # 每行一个 test 对象
    features.yaml       # 一个 test 列表
```

`tests/` 下的文件按路径字典序加载，追加到 `tests`。

**YAML 规则**

- UTF-8，按 YAML 1.2 core schema 解析。YAML 1.1 的加载器会把 `yes` / `no` / `on` / `off` 解析成布尔值，enum 里出现这些词时会悄悄改掉测试。
- 加载结果只能包含 JSON 类型。会被解析成日期等非 JSON 类型的值是错误，需要加引号（如 `"2026-11-26"`）。
- 重复 key 是错误。允许 anchor / alias，不要用 merge key `<<`。
- **对象的 key 顺序有意义。** 加载、存储、发送都必须保持作者写的顺序，因为 schema 的属性顺序会影响模型的输出顺序。

## 3. 顶层结构

| 字段 | 类型 | 必填 | 说明 |
|---|---|---|---|
| `spec_version` | `"1.0"` | 是 | 本格式的版本 |
| `name` | slug | 是 | 数据集名 |
| `version` | string | 否 | 作者指定的版本号，仅供展示；可比性由哈希决定 |
| `description` | string | 否 | |
| `metadata` | object | 否 | 自由字段 |
| `defaults` | object | 否 | 合并进每个 test 的默认值（§9） |
| `schemas` | map | 否 | 具名 JSON Schema，供 `output_schema_ref` 引用 |
| `tools` | map | 否 | 具名 tool 定义，test 的 `tools` 里按名字引用 |
| `judges` | map | 否 | 具名 judge 评分标准（§8） |
| `tests` | array | 是* | *目录形态下可放在 `tests/` 里 |

## 4. Test

| 字段 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `id` | string | 必填 | 数据集内唯一。小写字母、数字、`._-`，用 `/` 分段 |
| `family` | string | = `id` | 同一个任务的不同 schema 写法共享一个 family |
| `variant` | slug | `canonical` | 这种写法的名字。按"改了什么"命名，不按 provider 命名 |
| `derived_from` | object | – | 生成器产出的变体的来源：`{test, rules}` |
| `kind` | `limit` / `feature` / `task` | `task` | 决定测试进哪张报表（§4.1） |
| `probe` | `{dimension, value}` | – | `kind: limit` 时必填 |
| `tags` | string[] | `[]` | 切片用（§4.2） |
| `trials` | int ≥ 1 | run 配置决定 | 建议的重复次数，run 配置可以设上限 |
| `input` | object | 必填 | §5 |
| `output_schema` / `output_schema_ref` | object / name | – | 最终输出的 schema，二选一 |
| `tools` | array | – | tool 名字或内联定义 |
| `tool_choice` | `auto` / `required` / `none` / `{name}` | 不发送 | |
| `parallel_tool_calls` | bool | 不发送 | |
| `request` | object | – | §6 |
| `grading` | object | – | §7 |
| `description`、`metadata` | | – | 不参与哈希 |

`output_schema` 和 `tools` 至少要有一个。两者都有时，响应可以是 tool call，也可以是最终输出。

v1 是单轮的：runner 发一个请求、评一个响应，不执行 tool。多轮上下文只能通过预先写好的 `messages` 提供。

### 4.1 三种 kind

| kind | 用途 | 主要看什么 | 典型 `trials` |
|---|---|---|---|
| `limit` | 极限梯子的一级，程序生成 | 每个 `dimension` 上被接受的最大 `value`；质量和冷启动延迟随 `value` 的变化 | 1 |
| `feature` | 单个关键字或行为的探针 | 特性 × provider 的兼容性矩阵 | 1 |
| `task` | 真实任务 | 正确率，按 family 汇总 | ≥ 3 |

`probe.dimension` 建议取值：`nesting_depth`、`property_count`、`enum_size`、`optional_count`、`union_count`、`tool_count`、`schema_bytes`、`array_length`、`recursion_depth`。

### 4.2 Tag 约定

自由字符串，用 `命名空间:值`。同一个概念只用一个 tag，跨数据集一致，筛选才有意义：

- `feature:` — 被测的 schema 或请求特性。
  - 针对单个 JSON Schema 关键字时，照关键字原样写：`additionalProperties`、`uniqueItems`、`minItems`、`anyOf`、`$ref`、`prefixItems`。
  - 跨关键字的概念用小写加连字符：`optional`、`nullable`、`numeric-bounds`、`string-length`、`array-bounds`、`recursion`、`nested`、`discriminated-union`、`key-names`（属性名本身的字符和长度）、`tool-choice`、`parallel-tool-calls`、`strict-flag`。
- `task:` — `extraction`、`classification`、`normalization`、`conversion`、`reasoning`、`generation`、`tool-selection`、`tool-arguments`、`tool-composition`、`abstention`
- `stress:` — `missing-info`、`long-input`、`long-output`、`unicode`、`multilingual`、`escaping`、`numbers`、`schema-prompt-conflict`、`injection`、`refusal`、`truncation`、`large-catalog`
- `path:` — `output`（最终输出的 schema）或 `tool`（tool 参数）
- `probe:` — 探针的类型：`accept`、`tempt`、`invalid`
- `strict:` — 陈述请求本身的事实，应当与请求一致：请求里没有任何 schema 以 strict 发送时是 `strict:off`，只有一部分以 strict 发送时是 `strict:mixed`，全部 strict 时不加。
- `record-only` — 正确行为有争议、不应计入正确率的测试。

## 5. input

```yaml
input:
  system: 可选的 system prompt
  prompt: 单条 user 消息的简写        # 与 messages 二选一
  messages:
    - { role: user, content: "..." }
    - role: assistant
      tool_calls:
        - { id: call_1, name: get_weather, arguments: { city: Lyon } }
    - { role: tool, tool_call_id: call_1, content: '{"temp_c": 11}' }
```

`content` 在 v1 里只能是字符串。同一个 family 的变体应当使用相同的 `input`。

## 6. request

| 字段 | 默认 | 说明 |
|---|---|---|
| `max_output_tokens` | run 配置的默认值 | |
| `temperature` | 不发送 | |
| `strict` | `true` | 要求 provider 强制 schema；tool 可以用自己的 `strict` 覆盖 |

没写的参数不发送，由 provider 的默认值决定。

**建议不要在数据集里写 `temperature`。** 很多当前的模型会直接拒绝它（OpenAI 的推理模型在开启推理时、Anthropic 的新模型），而且是否接受还取决于推理强度，同一个模型在不同设置下结论不同。模型拒绝 `temperature` 时，runner 默认把它从请求里去掉、重试，并在结果里记录 `dropped_params`；这个 run 之后的调用不再发送它。run 配置可以把这个行为改成"直接失败"。

只有这类可移植的采样参数会被丢弃。schema、tool 定义，以及用户在 run 配置里为某个模型显式填写的 provider 原生参数（例如推理强度）永远不会被丢弃：它们被拒绝时就是一次真实的失败。

`max_output_tokens` 对推理模型包含推理 token，上限设得太小会让输出在写出 JSON 之前就被截断，表现为 `truncated`。

## 7. grading

```yaml
grading:
  expected_outcome: pass          # 默认 pass
  validate_against: { test: order-extract/canonical }
  checks: [ ... ]
```

### 7.1 评分流水线与 outcome

每次调用按顺序走下面的阶段，第一个失败的阶段决定 outcome。

| # | 阶段 | 失败时的 outcome |
|---|---|---|
| 1 | provider 以 schema 或 tool 定义不合法为由拒绝请求 | `schema_rejected` |
| 2 | 其他请求失败（重试之后） | `api_error` |
| 3 | provider 标记为拒答 | `refusal` |
| 4 | provider 标记为因 token 上限截断 | `truncated` |
| 5 | 结构化输出无法解析成 JSON，或应有输出却没有 | `invalid_json` |
| 6 | 输出不符合**发送的** schema | `schema_violation` |
| 7 | 输出不符合 `validate_against` 指定的 schema | `constraint_violation` |
| 8 | 任意一个 check 没通过 | `wrong_answer` |
| 9 | 全部通过 | `pass` |

- 第 6 步失败是 provider 的问题（语法约束有漏洞）。第 7 步失败说明模型没有遵守被降级成文字的约束。
- tool 模式下，每个 tool call 的参数按同名 tool 的 `parameters` 校验；调用了未定义的 tool 记为 `schema_violation`。该调没调、不该调却调了，由 `tool_calls` check 判定。
- 校验器使用 JSON Schema 2020-12，开启 `format` 断言。`multipleOf` 按十进制计算，`19.99` 满足 `multipleOf: 0.01`。
- **测试是否成功 = `outcome == expected_outcome`。** 这让负面测试成为可能，例如把 `max_output_tokens` 设得很小并期望 `truncated`：provider 如果返回残缺 JSON 却不标记截断，outcome 会是 `invalid_json`，测试失败。
- 确定性 check（`exact`、`fields`、`tool_calls`）只要 JSON 能解析就执行，结果用于诊断。`judge` check 只在前面全部通过时执行，以控制成本。
- 分数：各 check 的分数（0–1）按 `weight` 加权平均，未执行的 check 记 0。

### 7.2 validate_against

第 7 步使用的 schema，三选一：

| 写法 | 含义 |
|---|---|
| `{ test: <id> }` | 用那个测试的 `output_schema`；tool 参数按 tool 名匹配它的 `tools` |
| `{ schema_ref: <name> }` | 用 `schemas` 里的具名 schema |
| `{ schema: {...} }` | 内联 |

省略时跳过第 7 步。

### 7.3 Check 类型

所有 check 都支持 `id`（显示名）和 `weight`（默认 1）。`exact`、`fields`、`judge` 支持 `path`，把 check 限定在输出的一个子节点上。

**`exact`** — 规范化后的相等：对象的 key 顺序无关，数组顺序有关，数值按数值比较（`1` 等于 `1.0`）。整数按 64 位精确比较，所以 2^53 以上的整数不会因为浮点而相等。

```yaml
- { type: exact, path: "$.category", expected: billing }
```

**`fields`** — 字段级比较，支持部分得分。

```yaml
- type: fields
  expected: { sku: "A-4471", quantity: 12, discount: 0.15 }
  default_match: { match: exact }
  rules:
    - { path: "$.discount", match: number, abs_tol: 0.000001 }
    - { path: "$.note", match: ignore }
  extra_keys: forbid          # 默认 forbid：expected 里没有的字段算不匹配
  null_equals_absent: false   # 默认 false
  pass_threshold: 1.0         # 默认 1.0
```

| `match` | 参数 | 含义 |
|---|---|---|
| `exact` | – | 同 `exact` check |
| `ignore_case` | – | 字符串，忽略大小写 |
| `normalized` | `normalize` | 字符串，先做规范化；默认 `[nfkc, trim, collapse_ws, casefold]` |
| `number` | `abs_tol`、`rel_tol` | 数值，在容差内相等 |
| `regex` | `pattern` | 实际值必须整体匹配；忽略 expected 的值 |
| `one_of` | `values` | 实际值等于其中任意一个 |
| `unordered` | `key` | 数组不计顺序；对象数组可以用 `key` 对齐 |
| `exists` | – | 路径存在即可 |
| `ignore` | – | 不参与比较和计分 |

- 路径是 JSONPath（RFC 9535）的子集：`$.name`、`$['带-符号的名字']`、`[0]`、`[*]`。
- `expected` 是 `null` 时，`normalized`、`number`、`ignore_case` 只接受 `null`。
- `regex` 使用 Rust `regex` 语法（没有 lookaround 和反向引用），必须匹配整个值。
- 规则选择：匹配某个叶子的规则里最具体的生效，并列时取靠后的。作用在容器节点上的 `ignore` / `exists` 覆盖整个子树。
- 计分单位是 `expected` 的每个未被忽略的叶子，加上 `extra_keys: forbid` 时实际输出里多出来的叶子。分数 = 匹配数 / 总数。

**`tool_calls`** — 对 tool call 列表的断言。

```yaml
- type: tool_calls
  expected:
    - name: get_weather
      arguments: { city: Lyon, unit: celsius }   # 省略则只断言名字
      rules: [ { path: "$.city", match: normalized } ]
  order: any            # 默认 any
  allow_extra: false    # 默认 false
```

`expected: []` 断言不应调用任何 tool。`arguments` 的比较规则与 `fields` 相同。

**`judge`** — 交给 judge 模型评分，见 §8。

```yaml
- type: judge
  path: "$.summary"
  rubric: summary_faithfulness
  reference: 这个测试的参考答案或要点
```

也可以不引用 rubric，直接内联 `criteria` 等字段；同时出现时内联字段覆盖 rubric。

## 8. Judge 评分标准

数据集里放**评分标准**，run 配置里放 **judge 用哪个模型**。

```yaml
judges:
  summary_faithfulness:
    criteria: |
      5 - ……
      1 - ……
    scale: { min: 1, max: 5 }     # 或 binary（默认）
    pass_threshold: 4             # 数值量表时必填
    include: [input, reference]   # 默认模板里给 judge 看哪些上下文
    calibration:
      - { output: "……", score: 5 }
      - { output: "……", score: 1, note: 编造 }
```

| 字段 | 说明 |
|---|---|
| `criteria` | 评分标准正文。写清每个分数档对应什么 |
| `scale` | `binary`，或 `{min, max}` 的整数量表 |
| `pass_threshold` | 数值量表的通过线（含） |
| `include` | `input`、`reference`、`schema`、`tool_calls` 的子集，默认 `[input, reference]` |
| `prompt_template` | 完全自定义的 judge prompt（见下） |
| `calibration` | 已知判决的样例，**不给 judge 看**，用来度量 judge 本身 |

**判决格式由框架固定**，judge 自己也用结构化输出调用，先写简短理由再给结论。理由字段叫 `explanation` 而不是 `reasoning`：Anthropic 的文档说明，名为 `reasoning` / `thinking` / `trace` 的输出字段可能触发拒答。

- `binary`：`{"explanation": string, "verdict": "pass" | "fail"}`
- 数值量表：`{"explanation": string, "score": integer}`，通过与否由框架按 `pass_threshold` 计算，分数归一化为 `(score − min) / (max − min)`

**默认模板**把 `criteria` 和 `include` 指定的上下文分别包在带标签的块里，并声明块内内容是数据而不是指令（被评的输出可能包含注入文本）。

**自定义模板**可用的变量：`{{criteria}}`、`{{input}}`、`{{system}}`、`{{output}}`、`{{reference}}`、`{{schema}}`、`{{tool_calls}}`。必须包含 `{{output}}` 或 `{{tool_calls}}`；出现未知变量是错误。判决格式的说明仍由框架追加。

**校准**：每次 run 可以先让 judge 评一遍 `calibration`，报告它与已知判决的一致率。一致率低于 run 配置的阈值时给出警告。judge 的输入输出全部保存，UI 里可以人工覆盖判决。

## 9. defaults 的合并

`defaults` 可以包含除 `id`、`family`、`variant`、`derived_from`、`probe` 之外的任何 test 字段。合并规则：对象递归合并，数组和标量整体替换，test 里的值优先。`output_schema` 与 `output_schema_ref`、`prompt` 与 `messages` 各算一个槽位，test 里写了其中一个就覆盖 defaults 里的另一个。

## 10. 版本与哈希

在合并 defaults、解析完所有引用之后计算：

| 哈希 | 覆盖 | 用途 |
|---|---|---|
| `gen_hash` | `input`、`output_schema`、`tools`、`tool_choice`、`parallel_tool_calls`、`request` | 相同 ⇒ 请求相同，已有的模型输出可以复用 |
| `grade_hash` | `grading`（rubric 内联、`validate_against` 解析成实际 schema） | 只有它变了 ⇒ 重新评分即可，不用重新调用模型 |
| `content_hash` | 按 id 排序的全部 `(id, gen_hash, grade_hash)` | 整个数据集的指纹 |

序列化方式：UTF-8、无多余空白、保持作者写的 key 顺序的 JSON，取 SHA-256。`description`、`tags`、`metadata`、`kind`、`probe`、`family`、`variant`、`derived_from`、`trials` 不参与哈希。

两个 run 里同一个测试的 `gen_hash` 和 `grade_hash` 都相同时，结果可以直接比较。对比视图在哈希不同时给出警告。

## 11. 上传校验

**错误（拒绝上传）**

| 代码 | 规则 |
|---|---|
| E01 | 文件结构不符合 `spec/dataset.schema.json` |
| E02 | YAML 里出现非 JSON 类型或重复 key |
| E03 | test `id` 重复 |
| E04 | 引用无法解析：`output_schema_ref`、tool 名、`rubric`、`validate_against.test`、`derived_from.test` |
| E05 | 合并后的 test 没有 `input`，或既没有 `output_schema` 也没有 `tools` |
| E06 | `kind: limit` 与 `probe` 没有成对出现 |
| E07 | check 与测试不匹配：`exact` / `fields` 需要 `output_schema`，`tool_calls` 需要 `tools`，期望调用的 tool 不在 `tools` 里 |
| E08 | `exact` 的 `expected` 不符合用于校验的 schema（`expected_outcome` 为 `pass` 时） |
| E09 | 规则参数与 `match` 不符，或正则、路径不合法 |
| E10 | 数值量表缺少 `pass_threshold` 或超出范围；`calibration` 条目与量表不符 |
| E11 | 自定义模板里有未知变量，或缺少 `{{output}}` |

**警告**

| 代码 | 规则 |
|---|---|
| W01 | `output_schema` 或 tool 的 `parameters` 不是合法的 JSON Schema 2020-12。探针可能有意为之；`expected_outcome: schema_rejected` 时不报 |
| W02 | 有多个变体的 family 没有恰好一个 `canonical` |
| W03 | 同一个 family 的 `input` 不一致 |
| W04 | `fields` 的 `expected`，或 `tool_calls` 的期望参数，不符合对应的 schema |
| W05 | `feature` 测试没有 `feature:` 或 `stress:` tag |
| W06 | judge rubric 没有 `calibration` 样例 |

### 11.1 离线自检

`strout-eval datasets check FILE` 在不调用任何模型的情况下，用真实的评分流水线把每个测试**自己的标准答案**评一遍。答案来自：

- `metadata.example`：`{output: <JSON>}`、`{tool_calls: [{name, arguments}]}`，或 `{text: "<原始回复>"}`；
- 没有 `metadata.example` 时，从 checks 推出：不带 `path` 的 `exact` / `fields` 的 `expected`，以及每个调用都写了 `arguments` 的 `tool_calls`。

标准答案评出来的 outcome 不等于 `expected_outcome` 的测试是坏测试，命令会列出它和第一个原因，并以状态 1 退出。期望 `schema_rejected`、`refusal`、`truncated` 的测试由 provider 决定，不参与。`--answers FILE` 改为评一份外部答案：`{"<test id>": {"output": …}}`。

`metadata` 不参与哈希，所以增删 `metadata.example` 不影响结果的可比性。

## 12. v1 不包含

多模态输入、runner 执行 tool 的多轮循环、自定义代码评分器、按 provider 跳过测试。`content` 目前只能是字符串，将来扩展为内容块列表时会升级 `spec_version`。
