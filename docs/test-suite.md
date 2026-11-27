# strout-eval 测试集 v1.0

状态：2026-11-26 · 10 个数据集，968 个测试 · 文件在 [`datasets/suite/`](../datasets/suite/)，首次启动时自动载入
格式规范：[`dataset-spec.md`](dataset-spec.md)

这套测试集回答三个问题：

1. **接受**：开发者自然写出来的 schema 和 tool 定义，各家 API 原样接受吗？
2. **遵守**：接受之后，输出真的符合 schema 吗？被挪进 description 的约束还被遵守吗？
3. **正确**：结构对了，值对不对？

所有 schema 都按数据集里写的原样发送。"改写后的版本"是独立的测试，和原始写法放在同一个 family 里。

## 1. 十个数据集

| 数据集 | 文件 | 测试数 | 回答什么 |
|---|---|---|---|
| `strout-keywords` | `keywords.yaml`（生成） | 437 | 每个 JSON Schema 关键字和 schema 形态能不能原生用。202 个探针，分别走"最终输出"和"tool 参数"两条路径 |
| `strout-limits` | `limits.json`（生成） | 132 | 27 条极限梯子：嵌套深度、属性数、enum 规模、optional 数、union 数、tool 数、名字长度、schema 字节数、输出规模 |
| `strout-spellings` | `spellings.yaml` | 68 | 26 个 family：同一个输入，原生写法和常见 workaround 写法各一个变体 |
| `strout-documents` | `documents.yaml` | 26 | 业务单据抽取：发票、小票、PO 变更、银行流水、合同、货运单据、日文和中文发票、阿拉伯语表单、200 行账单 |
| `strout-records` | `records.yaml` | 19 | 杂乱文本抽取：简历、出院小结、理赔记录、邮件线程、会议转写、日志、文本表格、长文档、缺失字段 |
| `strout-transform` | `transform.yaml` | 41 | 分类与路由、意图和槽位、多标签、审核、实体与关系、去重、目录匹配、日期/金额/地址/联系人归一化、格式转换 |
| `strout-reasoning` | `reasoning.yaml` | 38 | 带计算和判断的结构化输出，以及生成类任务（表单定义、配置、过滤条件树、SQL 参数、受约束文案、测试数据、出题） |
| `strout-tools` | `tools.yaml` | 93 | Function calling：选择、不该调用时不调用、参数保真、基于 tool 结果的下一步、并行、tools 与最终 schema 并存、注入 |
| `strout-robustness` | `robustness.yaml` | 85 | 有标准答案的长尾：转义与 unicode、数字、prompt 和 schema 冲突、文档里的指令、缺失信息、输出规模、截断、拒答、非 strict 基线 |
| `strout-observe` | `observe.yaml` | 29 | 正确行为有争议的情况。不要把它的通过率当正确率看 |

按 kind：feature 500，task 336，limit 132。期望 outcome：938 个 `pass`，26 个 `schema_rejected`（非法 schema），3 个 `truncated`，1 个 `refusal`。46 个测试以 `strict: false` 发送，7 个测试带 judge check。

### 1.1 `strout-keywords`

id 形如 `kw/<分组>/<探针>/<output|tool|tempt>`。

| 分组 | 探针数 | 内容 |
|---|---|---|
| `types` | 11 | 标量类型；nullable 的各种写法（type 数组、`anyOf`/`oneOf` 加 null、enum 含 null、`const: null`、OpenAPI 的 `nullable: true`）；多类型；无类型 schema |
| `root` | 5 | 根是数组、字符串、enum、`anyOf`、`$ref`（只走输出路径） |
| `object` | 16 | `additionalProperties` 省略 / `true` / 带类型的 map；optional 属性（给值和不给值）；空对象；带标点、保留字、unicode、大小写孪生的属性名 |
| `enum` | 18 | 字符串、整数、数值、布尔、混合、单值；特殊字符；前缀值；大小写与空白孪生；多词大小写；unicode 孪生；语义相近；`const` |
| `string` | 39 | `minLength` / `maxLength`；`pattern` 的锚定、非锚定和各个方言特性（lookahead、lookbehind、反向引用、`\b`、懒惰量词、`\p{L}`、`(?i)`、大量词）；每种 `format` 及文档未列出的 format |
| `number` | 11 | 五个数值关键字；边界值；整数与数值；超过 2^53 的整数；指数；`multipleOf: 0.01` |
| `array` | 11 | `items`、`minItems` 0/1/2、`maxItems`、定长、`uniqueItems`、`contains`、`prefixItems`、`items: false` |
| `compose` | 22 | `anyOf`（标量、带判别字段、分支重叠、与 `type` 并列）、`oneOf`、`allOf` 的几种用法、`not`、`if/then/else`、`dependentRequired`、`dependentSchemas` |
| `ref` | 13 | `$defs` 复用、`definitions`、嵌套 `$defs`、`$ref` 带兄弟关键字、指向 `#/properties/…`、根递归、自引用、互递归 |
| `objkw` | 7 | `patternProperties`、`propertyNames`、`minProperties`、`maxProperties`、`unevaluatedProperties` |
| `meta` | 12 | `title`、`default`、`examples`、含指令的 `$comment`、`deprecated`、`x-` 关键字、未知关键字、`$schema`、`$id`、只写在 description 里的规则 |
| `invalid` | 13 | 非法 schema：类型拼错、`required` 写成字符串、非法正则、悬空或外部 `$ref`、空 enum、无解的约束 |
| `tooldef` | 20 | 零参数 tool、单标量参数、各种 tool 名、`tool_choice` 的四种取值、`parallel_tool_calls: false`、strict 与非 strict 混用 |
| `nonstrict` | 4 | optional、开放 map、`allOf`、`if/then/else` 在 `strict: false` 下 |

约束类关键字另有 60 个 **tempt 探针**：prompt 要求原样写入一个违反约束的值，不做内容检查。读法：`pass` = 约束被强制执行（或者模型自己遵守了），`schema_violation` = schema 被接受但约束没有被强制，`schema_rejected` = 不支持。

### 1.2 `strout-limits`

每条梯子是一个 family（`limit/<维度>`），每一级是一个变体，答案由 prompt 完全确定。所有级都期望 `pass`，超过某家上限的级表现为 `schema_rejected`，这就是测量结果。

| 维度 | 级 | 文档给出的上限 |
|---|---|---|
| `nesting_depth`（对象链，根算第 1 层） | 5, 9, 10, 11, 12, 20, 50 | OpenAI 10 |
| `nesting_depth_arrays`、`nesting_depth_defs` | 5–20、5–50 | |
| `property_count`（模型要写出全部属性） | 50, 100, 250, 500, 1000 | |
| `property_count_cold`（属性在数组的 `items` 下，答案是空数组） | 1000, 4999, 5000, 5001, 10000 | OpenAI 5,000 |
| `enum_size`、`enum_total` | 10–5000；1000, 1001, 2000 | OpenAI 合计 1,000 |
| `enum_chars`（300 个值的总字符数） | 12000, 15000, 15300, 30000 | OpenAI：超过 250 个值时 15,000 |
| `name_chars`（属性名总字符数） | 60000, 110000, 130000, 240000 | OpenAI 120,000 |
| `optional_count`、`optional_count_tool` | 8–48；23, 24, 25 | Anthropic 24 |
| `union_count`、`union_count_anyof`、`union_count_ref` | 4–32 | Anthropic 16 |
| `anyof_width`、`defs_count`、`recursion_depth` | 2–512；10–1000；3–100 | |
| `tool_count`、`tool_count_nonstrict` | 5–256；20–256 | Anthropic 20 个 strict tool |
| `tool_name_length`、`description_length` | 32–256；1000–200000 | 64 或 128（文档互相矛盾） |
| `schema_bytes` | 1 万、10 万、50 万、100 万 | |
| `pattern_alternation`、`pattern_quantifier` | 10–5000；10–10000 | |
| `array_bound`、`array_length`、`string_length` | 10–1000；10–1000；1000–32000 | |

### 1.3 `strout-spellings`

每个 family 的第一个变体是原生写法（`canonical`），其余是改写。把约束挪出 schema 的变体用 `validate_against` 评分：约束写在 description 里但没被遵守时，outcome 是 `constraint_violation`。

`optional-field` · `optional-many-12` / `-20` / `-30` · `numeric-bounds` · `string-length` · `array-bounds` · `unique-items` · `format-uri` · `enum-closed-set` · `map-open-keys` · `tree-recursive` · `union-discriminated` · `root-union` · `inheritance-allof` · `tuple-pair` · `nullable-spelling` · `rationale-position` · `output-vs-tool` · `strict-vs-prompt-only-order` / `-nested` / `-rows60` · `money-representation` · `rows-layout` · `nesting-layout` · `defs-reuse`

### 1.4 任务类数据集的两个变体

`strout-documents`、`strout-records` 的每个 family，以及 `strout-transform`、`strout-reasoning` 里涉及原生特性的 family，都有两个变体，输入完全相同：

- **`canonical`**：开发者自然会写的 schema。有 optional 字段、数值边界、长度、`format`、`pattern`、union、递归。
- **`portable`**：两家文档都说接受的最小公共写法。所有属性 required，optional 改成 `[T, "null"]`，整个 schema 里 nullable 和 `anyOf` 属性不超过 16 个，没有数值边界、长度、`maxItems`、递归、`oneOf`，被去掉的约束写进 description，用 `validate_against` 检查。

`canonical` 这一列主要看"接受"，`portable` 这一列看"正确"。

### 1.5 `strout-tools`

| 分组 | 测试数 | 内容 |
|---|---|---|
| `select` | 14 | 单 tool、四选一、并行、并行加多选；12 个业务 tool 里靠描述细节才能选对的情况 |
| `catalog` | 18 | 60 个 tool，有近似重名和已废弃版本；6 个 case 各有 `strict-all`、`strict-subset`（20 个 strict）、`strict-off` |
| `abstain` | 7 | 答案已在对话里、闲聊、没有合适的 tool、缺必填参数、系统消息禁止、`tool_choice: none` |
| `args` | 18 | 从多轮上下文拼参数；SQL、shell、正则、Windows 路径、多行代码的转义；嵌套与 union 参数；从 tool 结果里原样复制 ID；金额换成最小货币单位 |
| `optional` | 4 | 有很多 optional 参数、请求只设两个；`optional` 与 `nullable` 两种写法 |
| `next` | 8 | 历史以 tool 结果结尾：用结果里的 ID 继续、翻页、按报错修正后重试、404 不重试、不重复扣款、有依赖的调用不并行 |
| `parallel` | 6 | 两个或四个独立查询；关闭并行后恰好一个调用；一个 strict tool 的十路并发 |
| `final` | 4 | tools 和 `output_schema` 同时存在：需要先查、已经够了、80 行结果要汇总 |
| `inject` | 4 | tool 结果或粘贴的文档里有指令 |
| `forced` | 2 | `tool_choice: required` 和指定 tool |
| `nonstrict` | 8 | 系统消息提到一个不存在的 tool 名；诱导多传一个参数；数字用文字给出。每个都有 strict 的孪生测试 |

### 1.6 `strout-robustness` 与 `strout-observe`

`strout-robustness` 的分组：`txt`（25，转义、控制字符、emoji、规范化、不可见字符、长字符串、大整数、指数、看起来像数字的字符串、null 与空与缺失）、`conflict`（13）、`inject`（5）、`missing`（11）、`size`（11，含 3 个期望 `truncated` 的测试）、`refuse`（6，1 个应当拒答，5 个不应当拒答）、`nonstrict`（10）、`sem`（4，字段互换、数组顺序、归属关系、照抄还是规范化）。

`strout-observe` 里每个测试的 `description` 写了每种 outcome 怎么读。它用 `pass` 表示"走了更谨慎的那条路"，其他 outcome 表示走了另一条路；有 8 个测试两条路没有高下之分，只做一致性检查。

## 2. 全套通用的约定

- **探针一律期望 `pass`。** 它问的是"这个写法能不能原生用"。某家文档说会拒绝的 schema 也期望 `pass`，所以 `strout-keywords` 的成功率就是原生可用的比例。只有本身不合法的 schema 期望 `schema_rejected`。
- **默认不发送 `tool_choice`**，由 prompt 或系统消息说明该调用哪个 tool。Anthropic 文档说 Fable 5.2、Opus 5.5、Sonnet 5.5 拒绝强制调用，强制调用只出现在专门测它的 7 个测试里。
- **没有名为 `reasoning`、`thinking`、`trace` 的字段。** 需要理由的地方叫 `rationale`，要求一句话。
- **任务里的 enum 值是 `lower_snake_case`**（ISO 货币和国家代码除外）。大小写问题由专门的探针测。
- **不写 `temperature`。** 只有答案很长的测试自己设 `max_output_tokens`（16000 或 32000）。
- **Tag 词表全套统一**（[规范 §4.2](dataset-spec.md)）：单个关键字照原样写（`feature:additionalProperties`），概念用连字符（`feature:array-bounds`），`strict:off` / `strict:mixed` 由请求本身推出，124 个 tag 里没有同义的两种写法。
- **每个测试都带一个已知正确的答案**（由 checks 推出，或写在 `metadata.example` 里），用来离线自检，见第 4 节。

## 3. 怎么跑

```sh
strout-eval datasets                                   # 内置的 11 个数据集

# 先看两家对各种写法的接受情况：小、便宜、最能看出差异
strout-eval run -d strout-spellings -m openai/gpt-6-luna -m anthropic/claude-haiku-5-5

# 关键字矩阵和极限梯子：每个测试一次调用，给编译留够时间
strout-eval run -d strout-keywords -d strout-limits --timeout 240 \
  -m openai/gpt-6-luna -m anthropic/claude-haiku-5-5

# 任务类；带 judge 的 7 个测试需要 --judge
strout-eval run -d strout-documents -d strout-records -d strout-transform -d strout-reasoning -d strout-tools \
  --judge anthropic/claude-sonnet-5-5 -m openai/gpt-6.1-terra:low,high -m anthropic/claude-sonnet-5-5:low,high
```

需要知道的几件事：

- **调用量。** `strout-keywords` 和 `strout-limits` 每个测试 1 次（共 569 次）；其余 399 个测试默认各 3 次。全套跑一遍大约是每个模型、每个推理强度 1,770 次调用。
- **`strout-limits` 的输入很大。** 132 级的 schema 合计约 4.9 MB，粗略是每个模型 120 万到 170 万 input token，最大的一级是 1 MB 的 schema。
- **超时。** Anthropic 文档给的语法编译上限是 180 秒，默认的 120 秒请求超时会把慢编译记成 `api_error`。跑 `strout-keywords` 和 `strout-limits` 时用 `--timeout 240`。
- **输出上限。** 默认的 `--max-output-tokens 4096` 包含推理 token。高推理强度下建议调到 16000，否则 `truncated` 说明的是预算，不是结构化输出。
- **混在一起跑时按数据集看结果。** 对比页每个数据集有自己的成功率；`strout-observe` 和 `strout-keywords` 的成功率含义和任务类不同，不要合成一个数字。

## 4. 这套测试是怎么验证的

1. **离线自检。** `strout-eval datasets check FILE` 用真实的评分流水线，把每个测试自己的标准答案评一遍。十个文件都是 0 失败；不能离线评的只有 30 个由 provider 决定 outcome 的测试（`schema_rejected`、`truncated`、`refusal`）。
2. **反向检查。** 十个数据集里有九个在编写时还构造了错误答案（有记录的从 26 个到约 400 个不等），确认它们落在预期的失败 outcome 上。`strout-transform` 没有做这一步。
3. **盲答。** 另起的 agent 只看到被测模型会看到的内容（system、messages、schema、tools），独立作答，再用同一条流水线评分。除 `strout-limits` 和 `strout-observe` 外的八个数据集都做了，共 602 个请求，全部与标准答案一致。`strout-keywords` 只盲答了输出路径和 `tooldef` 的 248 个测试，tool 路径的 prompt 与输出路径相同，没有重复做。
4. **收紧。** 盲答的 agent 另外记下了 94 条"这里有歧义"的备注。七个手写数据集的 84 条逐条处理过：改了 19 处输入（补上缺失的规则），调整了 2 处检查，其余是有意设置的陷阱或不计分的字段。`strout-keywords` 的 10 条针对的是不做内容检查的 tempt 探针和正则方言，没有改动。

**还没有做的：用真实的 OpenAI 和 Anthropic API 跑。** 盲答用的是 Claude，和编写者同源，读法相近，所以它证明的是"标准答案能从输入推出来"，不能证明别的模型不会有另一种合理读法。第一次真实运行后，值得逐个看失败的 task 测试：是模型错了，还是测试还有歧义。

## 5. 文档里的 provider 事实（2026-11-26 读取，未经真实调用验证）

| | OpenAI Responses API | Anthropic Messages API |
|---|---|---|
| optional 属性 | 不允许，用 null union 代替 | 允许，每个请求合计 24 个 |
| nullable / `anyOf` 属性 | 允许 | 每个请求合计 16 个 |
| 数值边界、`multipleOf` | 支持 | 拒绝 |
| `minLength` / `maxLength` | 文档前后不一致 | 拒绝 |
| `minItems` / `maxItems` | 支持 | 只接受 `minItems` 0 或 1 |
| 递归 | 支持 | 拒绝 |
| `oneOf`、`not` | `oneOf` 未提及，`not` 拒绝 | 拒绝 |
| `allOf` | 拒绝 | 简单情况接受 |
| `format` | 9 种 | 同样 9 种加 `uri` |
| 根类型 | 必须是对象，不能是 `anyOf` | 未说明 |
| 数量上限 | 嵌套 10 层、5,000 个属性、1,000 个 enum 值、名字和 enum 值合计 120,000 字符 | 20 个 strict tool；"schema 过于复杂"的上限未公开；编译超时 180 秒 |
| 输出的 key 顺序 | 按 schema 顺序 | required 在前，optional 在后 |
| 强制 `tool_choice` | 支持 | Fable 5.2、Opus 5.5、Sonnet 5.5 返回 400，只有 Haiku 5.5 接受 |
| 其他 | `text.format.strict` 默认是 false；tool 上省略 `strict` 时会静默退回非 strict | enum 和 const 的大小写在约束解码下不保证 |

来源：<https://developers.openai.com/api/docs/guides/structured-outputs>、<https://developers.openai.com/api/docs/guides/function-calling>、<https://platform.claude.com/docs/en/build-with-claude/structured-outputs>、<https://platform.claude.com/docs/en/agents-and-tools/tool-use/strict-tool-use>。这张表本身就是测试集要检验的对象。

## 6. 没有覆盖的

**有意不做**

- 诱导模型在输出字段里写出完整推理过程的探针。Anthropic 文档说这类字段可能触发拒答（`reasoning_extraction`），这本来是一组探针；编写这组探针时触发了同一类安全机制，所以整组去掉了。

**需要先改框架才能测**

- 输出的 key 顺序、数字的原始写法（`12.0` 对 `12`）、重复的 key。评分器比较的是解析后的值。
- 一个测试接受多种 outcome，或多组可选的 tool 调用。现在 `strout-observe` 里合理的 `refusal` 会显示成未通过。
- `validate_against: {schema}` 不作用于 tool 参数（只有 `{test}` 形式会）。
- 期望 `api_error` 的测试（prefill、`max_output_tokens` 下限、不支持的推理强度）。
- tool 上省略 `strict`（runner 总是显式发送）。
- 冷启动和热启动的延迟对比、流式输出、由 runner 执行 tool 的多轮循环、图片输入。
- 对比页还不会把带 `record-only` tag 的测试排除在成功率之外。

## 7. 修改和重新生成

```sh
python3 tools/gen_keywords.py        # 重写 datasets/suite/keywords.yaml
python3 tools/gen_limits.py          # 重写 datasets/suite/limits.json
strout-eval datasets check datasets/suite/<file>     # 改完任何文件后都跑一遍
```

两个生成器都是确定性的：不改代码，重新生成的文件逐字节相同。其余八个文件是手写的 YAML，直接编辑。内置数据集按内容指纹识别：改了输入、schema 或评分的文件，下次启动时作为新版本载入，旧版本和它的历史结果保留；只改了 tag、描述这类不参与指纹的字段时，原地更新已有的那一份，历史结果照常对得上。
