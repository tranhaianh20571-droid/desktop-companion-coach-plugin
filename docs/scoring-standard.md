# AI 协作复盘 · 评分标准（v2 草案）

> 状态：**提案，尚未实现**。现行规则见 `crates/coach-core/src/insights.rs` 的 `RULES` 常量。
> 调研日期：2026-11-29。依据见文末「来源」。

## 0. 这份标准是什么、不是什么

**它是**：一份启发式的**习惯清单**。它回答「哪些协作习惯值得提醒」，每条规则尽量挂到一家官方指南上。

**它不是**：一个测量工具。官方文档只说「这件事重要」，从没说「超过 X% 算问题」，更没说「你 72 分」。所以：

- **哪些习惯重要**——有官方依据（见第 3 节每条的「依据」行）。
- **阈值是多少**——大部分是上游默认值或未校准的判断，不是官方数字（见每条的「阈值来源」行）。
- **扣几分**——**没有依据**。上游 `microsoft/AI-Engineering-Coach` 的权重是裸常量，无注释、无校准文档，README 自述「community effort, provided as-is」。本插件现行的 −25/−12/−5 还是移植时自行放大的。本草案回到上游原值，理由只是**有出处可追溯**，不是它们更对。

因此 UI 应当强调**相对趋势**（比上期、哪条从触发变通过），弱化绝对分数。分数只有自己和自己比才有意义。

## 0.1 为什么要改

现行 39 条规则移植自 `microsoft/AI-Engineering-Coach`，其中一部分假设已经和 2026 年各家官方指南不一致：

- 模型已经能自己读代码库推断出大部分约束，**再要求用户在提示里写约束、写结构，属于过度要求**（官方弱化，非否定）。
- 「全大写 / IMPORTANT 强调」被 Anthropic 明确列为**应当停止**的旧习惯——这是唯一一条官方明确否定的方向。
- 三家官方（Anthropic / OpenAI / Google）把「**给一个能跑的检查**」放在第一位，现行规则里它只是 5 条「代码把关」之一。
- 现行评分**只扣分**，用户分数低却不知道做什么能涨分。
- 一部分规则（作息、文档比例、项目集中度）**在任何官方指南里都找不到依据**。

## 1. 评分模型

### 1.1 分组

重组为四个组。「上下文管理」并入「会话节奏」——Anthropic 明确说上下文窗口已经不是主要约束。原「成本」类规则全部退役后不再单设一组，唯一保留的 `mcp-tool-bloat` 并入「规则沉淀」。

| 组 | id | 一句话目标 |
|---|---|---|
| 任务交代 | `task` | 模型缺的信息你给了吗 |
| 验证闭环 | `verify` | 模型说做完了，谁来证明 |
| 规则沉淀 | `rules` | 纠正过两次的事，写下来了吗 |
| 会话节奏 | `session` | 一个对话只做一件事 |

### 1.2 扣分

- 严重 **−12**、注意 **−7**、提示 **−3**。
  - 来源：上游 `src/core/detectors/scoring.ts` 的 `SEVERITY_PENALTIES = { high: 12, medium: 7, low: 3 }`。
  - 上游未解释为什么是这三个数；选它们只因为可追溯。
  - 现行 −25/−12/−5 是移植时放大的，无说明，本草案不沿用。
- 每组基准严重度：`verify` 和 `rules` 为「注意」，其余两组为「提示」。这是本草案的设计选择，依据是「三家官方把验证和沉淀排在前面」，**未校准**。
- 证据 ≥3 条时「提示」升「注意」（沿用现行逻辑，上游无此规则，是本插件添加的）。
- 组分 = `100 − Σ扣分`，下限 0。只统计状态为「触发」或「通过」的规则。
- 综合分 = 有可评项的组的平均（沿用现行 UI 计算）。

**换算影响**：从 −25/−12/−5 回到 −12/−7/−3，同样的触发情况分数会明显变高。新旧分数不可比，实现时应加 `schemaVersion` 字段。

### 1.3 正向加分（新增，未校准）

每组最多 3 条正向规则，每条满足加 **3 分**（与一个「提示」级扣分等值），组分上限 100。正向规则只在「可评估」时生效，样本不足不加分也不扣分。

组分公式：`min(100, 100 − Σ扣分 + Σ加分)`。

**声明**：正向加分在本草案之前没有任何先例——上游没有，官方指南也没建议「加分」。它的作用是让用户看到「做什么能涨分」，**+3 这个数值和「加分」这个机制本身都是未校准的设计**。建议上线前先做一轮用户测试；如果用户反馈分数失真，第一步就该去掉它。

### 1.4 状态

每条规则输出四种状态之一：`triggered`（触发，扣分）、`passed`（通过，不扣）、`bonus`（正向，加分）、`insufficient`（样本不足，不参与）。

UI 现有的 `bySeverity` 排序、`GroupScore` 结构可直接复用，只需新增 `bonus` 状态的样式。

## 2. 现行规则逐条处置

现行规则共 **39 条可评估**（`RULES` 常量：prompt 15 + hygiene 8 + review 5 + tools 8 + context 3）+ **9 条无法评估**（`UNSUPPORTED` 常量）。

处置分六类，**几类的区分很重要**：

- **保留 / 改判**：规则方向有官方依据，继续保留；「改判」表示调整判定逻辑或阈值。
- **官方否定**：官方明确说这是应当停止的做法。只有 1 条。
- **官方弱化**：官方说这件事不再重要或不必强求，但没说它错。这类规则退出评分，因为继续扣分缺乏支持。
- **缺乏依据**：任何官方指南都没提过。这不是「有依据反对」，只是「没人支持」——退役它们的理由是减少噪音，不是它们有害。
- **退役（用户决定）**：产品层面的判断，不基于官方依据。见 3.1.1、3.3.1、3.3.3 和 2.6 的说明。

核对结果：39 条可评估规则里 **22 条进入第 3 节**，1 条官方否定，2 条官方弱化，5 条缺乏依据，7 条退役（用户决定），2 条改名为新规则（`high-cancellation` → `blind-recancel`，`copy-paste-blindness` → `no-verification`）。另有 9 条原「无法评估」规则全部退役（用户决定），见 2.6。无遗漏。

### 2.1 提示词质量组（prompt，现行 15 条可评估 + 1 条无法评估，后者退役）

- `lazy-prompting` 提示过短 → **保留，改判**。阈值不变（有效长度 <30 的占比 >30%），但只统计「动手改代码的轮次」里的短提示。纯问答的短提示不算——OpenAI 明确说「不完美的提示也能用」，短问答没有问题。
- `caps-lock` 全大写喊话 → **官方否定，合并**。Anthropic 的「What you can stop doing」表把「Add IMPORTANT or ALL CAPS」列为旧模型时代的做法，并指出强调会让当前模型**过度**应用规则。但要注意：现行规则惩罚的是用户在提示里用全大写，这和官方方向其实一致——真正该退出的是把它当作一条独立规则。并入 `frustration-signals`（全大写本质是情绪表达），不再单独计分。
- `frustration-signals` 情绪化追问 → **保留**。阈值不变（≥2 次触发，≥8 次升级）。和模型能力无关，是沟通效率问题。
- `profanity` 提示中有粗话 → **保留**。阈值不变。
- `low-constraint-usage` 缺少约束 → **官方弱化，退役**。Anthropic 说「只写模型自己看不到的东西」，OpenAI 说「提示不必完美也有效」。官方**没有说**写约束是错的，只是不再要求。但继续为此扣分缺乏支持，所以退役。
- `no-spec-structure` 开场缺少结构 → **官方弱化，退役**。OpenAI 四要素是「有就用、没有不强求」，Anthropic 首选入口是 Plan 模式。同样是弱化，不是否定。
- `no-spec-driven-development` 很少按方案推进 → **改判并升格**。这是三家共识（先规划再执行），阈值放宽到：≥3 轮对话中按方案推进 <30%（原 20%），≥5 个对话。移到 `task` 组。
- `repeated-prompts` 重复相同的提示 → **保留，改判**。只统计**跨会话**重复；同一会话内的重复多为正常追问。
- `verbose-output` 短问题换来超长回答 → **保留**。阈值不变。
- `verbose-prompt-no-compression` 长提示客套话多 → **缺乏依据，退役**。五家官方文档都没提过「客套话」。退出评分的理由是减少噪音。
- `no-file-context` 很少给出文件上下文 → **保留，降为基准「提示」**。阈值不变。模型自己能搜文件，但给路径仍然有帮助。
- `excessive-file-context` 一次塞入过多文件 → **保留**。阈值不变。
- `agent-mode-for-asks` 简单问答占用智能体 → **保留，改判**。只算连续 ≥3 条零工具短问；单条不算。
- `context-engineering-gaps` 上下文工程缺口 → **改判**。五项检查改为四项（去掉「文件引用」，模型自己能读）：子代理、技能、MCP 工具、说明文件。缺 2 项触发，缺 4 项升级。
- `low-markdown-ratio` 代码多文档少 → **缺乏依据，退役**。没有任何官方指南用「文档/代码行数比」衡量协作质量，且容易误伤小项目。
- `instruction-bloat` 说明文件过长 → **退役（用户决定）**。原本无法评估（会话库只记录说明文件是否存在，不取长度）。技术上可以改成取长度，Anthropic 也给了 200 行的建议，但判断是否值得做之后决定不做。见 2.6。

### 2.2 会话习惯组（hygiene，现行 8 条可评估 + 1 条无法评估，后者退役）

- `abandon-sessions` 单轮即弃的对话多 → **保留**。阈值不变。
- `mega-sessions` 超长对话 → **保留**。阈值不变（≥50 轮）。
- `high-cancellation` 频繁中断 → **改判**。中断本身不扣分（Google 把 `esc` 列为**推荐**的纠偏手段）；只有「中断后没补充说明就直接重发」才算。新 id：`blind-recancel`。
- `late-night-coding` 深夜工作 → **缺乏依据，退役**。五家官方文档都没有把作息和 AI 协作质量挂钩。
- `weekend-overwork` 周末工作偏多 → **缺乏依据，退役**。同上。
- `slow-responses` 首字响应慢 → **退役（用户决定）**。首字延迟取决于模型、网络和服务商负载，用户无能为力。见 3.3.3。
- `runaway-agent-loops` 智能体陷入长循环 → **保留**。阈值不变（单轮 ≥40 工具，≥3 次）。
- `broken-flow-state` 专注被打断 → **保留**。阈值不变。
- `session-drift` 对话主题漂移 → **退役（用户决定）**。原本无法评估（没有工作类型分类数据）。评估过用规则、用 LLM、用 Jev 决策模型三条路，最后决定不做。见 2.6。

### 2.3 代码把关组（review，现行 5 条可评估 + 3 条无法评估，后者退役）

- `copy-paste-blindness` 大段代码未要求验证 → **改判并升格为核心规则**。三家官方都把它排第一。新定义见 3.2 的 `no-verification`。
- `speed-accept` 秒接受大段改动 → **保留**。阈值不变。
- `vibe-coding` 凭感觉写代码 → **保留，改判**。判定从「首条无结构」改为「未用过规划」，因为 `no-spec-structure` 已退役，避免自相矛盾。
- `tunnel-vision` 长期只盯一个项目 → **缺乏依据，退役**。单项目专注是正常工作形态，没有任何官方指南认为这是问题。
- `yolo-mode` 几乎全程自动执行 → **保留，改文案**。建议改为「不可逆操作（删除、部署、数据库）前切到需要确认的模式」，不再建议全面关自动。
- `auto-approve-terminal` 终端命令自动批准 → **退役（用户决定）**。原本无法评估（ZCode 没有逐条记录命令的批准方式）。见 2.6。
- `no-devcontainer` 没有隔离环境 → **退役（用户决定）**。原本无法评估（会话库没有容器或沙箱信息）。见 2.6。
- `no-language-exploration` 很久没接触新语言 → **退役（用户决定）**。原本无法评估（需要至少 4 周按周统计，复盘窗口最长 30 天），且和协作质量无关。见 2.6。

### 2.4 工具与模型组（tools，现行 8 条可评估 + 4 条无法评估，后者退役）

- `model-overreliance` 过度依赖单一模型 → **退役（用户决定）**。用几个模型是用户自己的选择。见 3.3.3。
- `reasoning-effort-overuse` 推理档位偏高 → **退役（用户决定）**。推理档位是用户按任务自行选择的，插件不应评判。和 `premium-waste` 一起退。
- `premium-waste` 简单问题用了高推理档 → **退役（用户决定）**。同上。
- `cache-hit-starvation` 缓存命中率低 → **退役（用户决定）**。缓存命中由服务商策略决定，用户无能为力。
- `mcp-tool-bloat` 单个对话工具过多 → **保留，移到 `rules` 组**。阈值不变。见 3.3.2。
- `no-plan-mode` 没用过计划模式 → **退役（用户决定）**。见 3.1.1。
- `no-skills` 没用过技能 → **退役（用户决定）**。见 3.3.1。
- `no-custom-instructions` 很少带项目说明文件 → **保留**。阈值不变。
- `agentic-no-tools` 智能体没用工具 → **退役（用户决定）**。原本无法评估——ZCode 每轮都是智能体模式，这个概念在 ZCode 里不成立，已并入 `agent-mode-for-asks`。见 2.6。
- `auto-avoidance` 不用自动选模型 → **退役（用户决定）**。原本无法评估——ZCode 没有自动选模型这个功能。见 2.6。
- `no-slash-commands` 很少用斜杠命令 → **退役（用户决定）**。原本无法评估（会话库不记录斜杠命令），且「有没有用某个功能」不是协作质量的判据，和 `no-plan-mode`、`no-skills` 同理。见 2.6。
- `premium-for-lookup-questions` 强模型查简单资料 → **退役（用户决定）**。原本无法评估（没有模型价位分级）。它原本指向的 `premium-waste` 已退役，这条也没了着落。见 2.6。

### 2.5 上下文管理组（context，3 条）

- `compaction-storms` 上下文反复压缩 → **保留**。阈值不变。
- `context-overflow` 上下文溢出 → **保留**。阈值不变。
- `runaway-context-growth` 上下文持续膨胀 → **保留，基准从「注意」降为「提示」**。Anthropic 明确说 1M 窗口下很少会耗尽上下文，膨胀本身不是问题，溢出才是。

### 2.6 原「无法评估」的 9 条全部退役（用户决定，2026-11-29）

这 9 条原本在 `UNSUPPORTED` 常量里，状态是「无法评估」——不参与评分，但会出现在诊断列表里显示「无法评估」。现在全部退役，理由分三种：

**缺数据，且不值得补**（4 条）：`session-drift`、`auto-approve-terminal`、`no-devcontainer`、`no-slash-commands`。ZCode 会话库里没有对应字段。要做只能等 ZCode 加字段，或者引入外部模型。

- `session-drift` 对话主题漂移是其中唯一评估过「补数据」方案的：纯规则分不清「推进同一任务」和「换任务」（连贯对话里每条提示本来就不一样）；用 LLM 会破坏评分的确定性；用 Jev 决策模型技术上可行，但要把用户提示发给第三方，中文准确率也没有公开评测。权衡后决定不做。`mega-sessions`（超长对话）已经间接覆盖了「该 `/clear` 没 `/clear`」的后果。

**概念在 ZCode 里不成立**（3 条）：`agentic-no-tools`（ZCode 每轮都是智能体模式）、`auto-avoidance`（ZCode 没有自动选模型）、`premium-for-lookup-questions`（没有模型价位分级，且它指向的 `premium-waste` 已退役）。

**有数据但判断不值得做**（2 条）：

- `instruction-bloat` 说明文件过长：会话库只记录说明文件是否存在，改成取长度技术上可行，Anthropic 也给了 200 行的建议。但现在的 SQL 是按「文本里出现过 AGENTS.md 字样」匹配的，要量长度必须先精确识别出说明文件正文，否则会把一条提到 AGENTS.md 的长回复当成说明文件。判断不值得这个成本。
- `no-language-exploration` 很久没接触新语言：需要至少 4 周按周统计，窗口最长 30 天，且和协作质量无关。

**实现上的影响**：`UNSUPPORTED` 常量可以整个删掉，UI 里「无法评估」这个状态（`STATUS_LABEL` / `STATUS_TONE` 里的 `unsupported`）也随之去掉。这会让诊断列表少 9 行噪音。

## 3. 新规则表

下面是重组后的完整规则表。每条规则包含：**触发**（扣分条件）、**升级**（升为「严重」的条件，无则不升级）、**信号**（会话库里用什么判断）、**阈值来源**（这个数字从哪来）、**依据**（为什么这条习惯重要）。

**阈值来源**分五档，看的时候请分清：

- **官方数字**：某家官方文档明确给了这个数。本表里只有 2 条，且都只是「部分」——官方给的是原则（「纠正两次」），触发门槛仍是本草案定的。
- **上游默认**：与 `microsoft/AI-Engineering-Coach` 的默认阈值一致。有出处，但上游自己也没解释为什么。
- **上游改值**：上游有默认值，本草案或本插件改过。改动是未校准的判断。
- **本插件自定**：上游没有这条规则，是本插件为 ZCode 适配时新增的。
- **未校准**：本草案新增，数字没有依据。

正向规则标 **[正向]**，满足条件时加分；现有正向规则全部是「未校准」。

### 3.1 任务交代组（task）

基准严重度「提示」。

- **`no-spec-driven-development` 很少按方案推进**（改判自 prompt 组）
  - 触发：≥3 轮的对话中，开场引用方案/需求文档、或用过 Plan 模式的不到 30%，至少 5 个对话。
  - 升级：不到 15%。
  - 信号：`mentions_spec(首条提示)`、`reply.plan`、工具名以 `planmode` 结尾。
  - 阈值来源：**上游改值**。上游 `specRate 0.2 / planRate 0.15 / minAgentSessions 5`。本草案放宽到 30% 是未校准的判断；「先规划」本身是三家共识。
  - 依据：三家共识。Anthropic「先和 Claude 头脑风暴」、OpenAI「Plan first for difficult tasks」、Google「Explore, plan, then execute」。
  - **注意**：这条规则保留，但它和下面退役的 `no-plan-mode` 共享信号。区别是：本条看「按方案推进的比例」，核心是**方案文档**；`no-plan-mode` 看的是「从未用过计划模式」，是独立的「有没有用某功能」规则。如果你希望连 Plan 模式信号也不计，把信号收窄为 `mentions_spec(首条提示)` 即可。

#### 3.1.1 本组已退役的规则（用户决定，2026-11-29）

- `no-plan-mode` 没用过计划模式 + 正向 `uses-plan-mode`：**「有没有用某个功能」不是协作质量的判据**。计划模式只是实现「先规划」的一种方式，用户可以用方案文档、口头交代等方式达到同样效果。上面 `no-spec-driven-development` 已经覆盖了「有没有规划」这件事，且不绑定具体功能。两条一起退，避免只留一条造成暗示。

- **`vague-bug-report` 问题只给现象不给判据**（新增）
  - 触发：含「报错/不行/失败/坏了/bug/异常」等词的提示 ≥5 条，其中既没有错误原文、也没有期望结果描述的超过 60%。
  - 升级：超过 80%。
  - 信号：`is_bug_report(text) && !has_error_text(text) && !has_expected(text)`。
  - 阈值来源：**未校准**。本草案新增。「报错提示里 ≥60% 没有错误原文也没有期望结果」没有官方或上游依据；「描述现象 + 说清什么叫修好」是 Anthropic 的建议。
  - 依据：Anthropic「写具体提示：点明文件、描述现象、说清什么叫修好」；OpenAI 四要素里的「Done when」。

- **`lazy-prompting` 提示过短**（改判）
  - 触发：**动手改代码的轮次**里，有效长度 <30 的提示超过 30%，样本 ≥11 条。
  - 升级：超过 60%。
  - 信号：`a.turns[i].action && eff(i) < 30`。
  - 阈值来源：**上游默认**。`minChars 30 / maxRatio 0.3 / minSample 10` 与上游一致。只统计动手轮次是本草案的改判（依据 OpenAI「不完美的提示也能用」），分母变了但阈值没变。
  - 依据：OpenAI「不完美的提示也能用」——所以只看真正需要交代的动手任务，纯问答不算。

- **`excessive-file-context` 一次塞入过多文件**（保留）
  - 触发：单条提示附 ≥30 个文件，至少 10 次。
  - 升级：≥40 次。
  - 信号：`prompts[i].files >= 30`。
  - 阈值来源：**上游默认**。`minFiles 30 / minOutliers 10` 与上游一致。
  - 依据：Anthropic「Connected MCP servers add tool names to context even when unused」同理——无关内容占用注意力。

- **`no-file-context` 很少给文件上下文**（保留）
  - 触发：无附件、未提路径、也未写行的提示超过 70%，样本 ≥11 条。
  - 升级：不升级。
  - 信号：`files == 0 && !mentions_files(text) && turns[i].added == 0`。
  - 阈值来源：**上游默认**。`maxNoContextRate 0.7 / minSample 10` 与上游一致。
  - 依据：三家都建议用 `@` 引用文件，但模型自己也能搜，所以只降权不退役。

- **`repeated-prompts` 跨会话重复相同提示**（改判）
  - 触发：同一指纹的提示出现在 ≥2 个不同会话，且总计 ≥3 条。
  - 升级：总计 >20 条。
  - 信号：`fingerprint(text)`，按 `session` 分组后只保留跨会话的簇。
  - 阈值来源：**上游默认**。`minDuplicates 3 / highThreshold 20` 与上游一致。只算跨会话是本草案的改判。
  - 依据：OpenAI「同样的提示反复用就该做成技能」；Anthropic「重复的流程放进 skills」。

### 3.2 验证闭环组（verify）— 新组

基准严重度「注意」。这是三家官方一致排在第一位的习惯。

- **`no-verification` 写完代码没有检查**（改判自 `copy-paste-blindness`，升格为核心）
  - 触发：某轮写入 ≥20 行（原 50）后，到下一轮用户提示之前，既没有 `bash`/`powershell` 调用，该轮提示和下一条提示里也没提测试/检查，≥3 个对话。
  - 升级：≥10 个对话。
  - 信号：`turns[i].added >= 20`，其后是否有 shell 工具调用，`asks_verification`。
  - 阈值来源：**上游改值**。上游 `copy-paste-blindness` 默认 `minAiLoc 50`。本草案降到 20 行、≥3 个对话是未校准的判断；「给一个能跑的检查」是三家共识。
  - 依据：三家一致。Anthropic「Claude stops when the work looks done… give it something that comes back pass or fail」；OpenAI「ask it to run the relevant checks before you accept」；Google「Establish verification loops… the single most effective way」。

- **`speed-accept` 秒接受大段改动**（保留）
  - 触发：写入 ≥20 行后 15 秒内就发下一条，至少 5 次。
  - 升级：≥20 次。
  - 信号：`turn_gap_after(i) in 0..=15_000`。
  - 阈值来源：**上游默认**。`minAiLoc 20 / maxGapMs 15000 / minOccurrences 5` 与上游一致。
  - 依据：OpenAI「review the work before you accept」。

- **`vibe-coding` 凭感觉写代码**（保留，改判）
  - 触发：对话 ≤5 轮、写入 ≥100 行代码、且全程未用 Plan 模式也未引用方案文档，≥3 个对话。
  - 升级：≥10 个对话。
  - 信号：`list.len() <= 5 && added >= 100 && !planned(s)`。
  - 阈值来源：**上游改值**。上游 `minAiLoc 100 / maxUserPrompts 5 / minSessions 3`。判定条件从「首条无结构」改为「未用过规划」是本草案的改判。
  - 依据：OpenAI「Skipping planning on multi-step tasks」是常见错误。**注意**：原判定用「首条无结构」，但 `no-spec-structure` 已退役（官方不再要求分点格式），所以这里改为看「有没有规划」，避免自相矛盾。

- **`yolo-mode` 不可逆操作无人把关**（改文案）
  - 触发：自动执行模式的回复超过 90%，至少 15 次。
  - 升级：不升级。
  - 信号：`reply.yolo`。
  - 阈值来源：**上游默认**。`autoApproveRate 0.9 / minConfirmations 15` 与上游一致。文案按 Anthropic 现行做法改写。
  - 依据：Anthropic「`bypassPermissions` 只在一次性容器里才合理」。改文案为「删除、部署、数据库这类撤不回的操作，切到需要确认的模式」，不再建议全面关自动。

- **`blind-recancel` 中断后不说明就重发**（改判自 `high-cancellation`）
  - 触发：被中断的轮次中，下一条提示既不是纠正方向、也不是补充信息的超过 50%，至少 5 次。
  - 升级：超过 80%。
  - 信号：`turns[i].cancelled`，且下一条提示不含 `has_redirect(text)`（「不对/不是/停/换个/我要的是」等）。
  - 阈值来源：**未校准**。本草案改判自 `high-cancellation`（上游 `maxRate 0.15 / minSample 10`）。「>50% 的中断后没有重新定向」是新阈值，没有依据。
  - 依据：Google 把 `esc` 列为**推荐**的纠偏手段，所以中断本身不扣分；Anthropic「Esc 后可以重新定向而不丢工作」——重点是**有没有重新定向**。

- **`runaway-agent-loops` 智能体陷入长循环**（从 hygiene 组移入）
  - 触发：单轮调用 ≥40 个工具，至少 3 次。
  - 升级：≥12 次。
  - 信号：`turns[i].tools >= 40`。
  - 阈值来源：**上游改值**。上游默认 15，本插件已按 ZCode 智能体改为 40（见现行 `RULES` 注释）。40 是本插件自定，不是上游或官方数字。
  - 依据：Anthropic「给停止条件；连续 8 次被 Stop hook 拦下会强制结束」。这条本质是「没给停止条件」。

- **`context-overflow` 上下文溢出**（从 context 组移入）
  - 触发：出现超出上下文或输出被截断的轮次。
  - 升级：≥5 轮。
  - 信号：`turns[i].exceeded`。
  - 阈值来源：**本插件自定**。上游无此规则（见 `UNSUPPORTED` 之外的 ZCode 适配）。「出现即触发、≥5 轮升级」是本插件自定。
  - 依据：Anthropic「缩小一次处理的范围」。

- **[正向] `asks-for-check` 主动要求验证**
  - 加分：提示里提到测试/检查的占动手轮次的 ≥40%，样本 ≥10 轮。
  - 信号：`asks_verification(text) && turns[i].action`。
  - 阈值来源：**未校准**。本草案新增。≥40% 的门槛没有依据。
  - 依据：三家共识的正向面。

### 3.3 规则沉淀组（rules）— 新组

基准严重度「注意」。Anthropic 和 OpenAI 都把「同一错误出现两次就写进说明文件」作为核心习惯。

- **`no-custom-instructions` 没有项目说明文件**（从 tools 组移入）
  - 触发：提示 >20 条，带 AGENTS.md/CLAUDE.md 的对话不到 5%。
  - 升级：不升级。
  - 信号：`data.instructions[s]`。
  - 阈值来源：**上游默认**。`minRate 0.05 / minReqs 20` 与上游一致。
  - 依据：三家共识。Anthropic「Keep CLAUDE.md short」、OpenAI「AGENTS.md is the best place to encode how you want Codex to work」、Google「Write a codebase rule file」。

- **`repeat-corrections` 同一件事反复纠正**（新增）
  - 触发：同一会话内，含纠正词（「不对/不是这样/我说的是/又/还是/重新」）的提示连续出现 ≥3 次，至少 3 个会话。
  - 升级：≥6 个会话。
  - 信号：`has_correction(text)`，按会话统计连续段。
  - 阈值来源：**官方数字（部分）**。「纠正两次就该写下来」来自 Anthropic Memory 指南和 OpenAI Codex 指南，有官方依据。但「连续 ≥3 条、≥3 个会话」的触发门槛是本草案自定。
  - 依据：Anthropic「Anything you've had to correct twice already」就该写进说明文件；「corrected the same thing twice and it's still wrong → `/clear` 加一条新提示」。OpenAI「When Codex makes the same mistake twice, ask it for a retrospective and update AGENTS.md」。

- **`stale-session` 纠正两次仍不对还不换对话**（新增）
  - 触发：同一会话内连续 ≥3 条纠正提示后，没有新开对话也没有压缩，继续在同一会话里追发的，≥3 个会话。
  - 升级：不升级。
  - 信号：连续纠正段之后是否出现 `compaction` 或会话结束。
  - 阈值来源：**官方数字（部分）**。「纠正两次仍不对就 /clear 换对话」来自 Anthropic，有官方依据。「连续 ≥3 条纠正后继续追发、≥3 个会话」是本草案自定。
  - 依据：Anthropic「If you've corrected the same thing twice and it's still wrong, a third correction mostly adds to a conversation that already contains two failed attempts… `/clear` plus one new prompt works better almost every time」。

- **`context-engineering-gaps` 上下文工程缺口**（改判）
  - 触发：提示 ≥30 条；子代理、技能、MCP 工具、说明文件四项中缺 ≥2 项。
  - 升级：缺 ≥4 项。
  - 信号：工具名 `agent`/`task`、`skill`、`mcp__` 前缀；`instruction_share < 0.05`。
  - 阈值来源：**上游改值**。上游 `minReqs 30 / fileRefMinRate 0.1 / instructionMinRate 0.05`。去掉「文件引用」一项是本草案改判。
  - 依据：四项里每一项都有三家之一的明确建议；去掉「文件引用」是因为模型自己能读文件。

- **[正向] `instruction-file-present` 有项目说明文件**
  - 加分：带 AGENTS.md/CLAUDE.md 的对话占 ≥50%，样本 ≥5 个对话。
  - 信号：`data.instructions[s]`。
  - 阈值来源：**未校准**。本草案新增。≥50% 的门槛没有依据。
  - 依据：三家共识的正向面。

- **[正向] `uses-subagents` 用了子代理**
  - 加分：子代理调用 ≥3 次。
  - 信号：工具名 `agent` 或 `task`。
  - 阈值来源：**未校准**。本草案新增。≥3 次的门槛没有依据；且 Anthropic 明确说子代理**不是**必需的，这条加分项争议最大，建议优先考虑去掉。
  - 依据：Anthropic「Subagents are still great for parallel work, keeping noisy output out of your way, and independent review」；Google「Fan out using parallel subagents」。

#### 3.3.1 本组已退役的规则（用户决定，2026-11-29）

- `no-skills` 没用过技能 + 正向 `uses-skills`：**同 3.1.1 的理由——「有没有用某个功能」不是协作质量的判据**。技能只是沉淀规则的一种载体，说明文件（`no-custom-instructions`）已经覆盖了「有没有把规则写下来」这件事。两条一起退。
- 连带影响：`context-engineering-gaps` 的四项检查里仍保留「技能」一项。这是复合规则里的一个子项，不是独立规则，所以不动；如果你希望彻底去掉，把它改为三项（子代理、MCP 工具、说明文件），缺 2 项触发、缺 3 项升级。

#### 3.3.2 从 cost 组并入的规则

`cost` 组原有 5 条，其中 4 条已退役（见 3.3.3），只剩 `mcp-tool-bloat` 一条。它衡量的是「有没有按需整理工具集」，和「有没有写说明文件」是一类——都是环境配置习惯，所以并入本组。

- **`mcp-tool-bloat` 单个对话工具过多**（从 cost 组并入）
  - 触发：单个对话用了 >40 种工具，≥3 个对话。
  - 升级：不升级。
  - 信号：按会话统计工具名去重数。
  - 阈值来源：**上游默认**。`maxToolsPerSession 40 / minSessions 3` 与上游一致。
  - 依据：Anthropic「Connected servers add tool names and instructions to context even when you're not using them, so it's worth turning off the ones you don't need」。

#### 3.3.3 原 cost 组已退役的规则（用户决定，2026-11-29）

`cost` 组（原「成本与工具」）5 条规则全部退役，**该组撤销**。这不是基于官方依据的判断，是产品决定：

- `reasoning-effort-overuse` 推理档位偏高 + `premium-waste` 简单问题用了高推理档 + 正向 `effort-matched`：**推理档位是用户按任务自行选择的，插件不应评判**。三条一起退，避免只留一条造成暗示。
- `cache-hit-starvation` 缓存命中率低：**缓存命中由服务商策略决定，用户无能为力**。Anthropic 说缓存约一小时过期，DeepSeek 按前缀单元匹配，都不受用户控制。
- `slow-responses` 首字响应慢：**首字延迟取决于模型、网络和服务商负载，用户无能为力**。与缓存命中同理。
- `model-overreliance` 过度依赖单一模型：**用几个模型是用户自己的选择**。Anthropic 也明确说换模型不会带来更好的答案，多模型不是硬要求。

这些信息（档位分布、缓存命中率、首字延迟、模型分布）仍可保留在统计面板里作为**参考数据**，只是不再参与评分。

### 3.4 会话节奏组（session）

基准严重度「提示」。核心原则来自 OpenAI「Keep one chat per coherent unit of work」和 Anthropic「`/clear` between unrelated tasks」。

- **`abandon-sessions` 单轮即弃的对话多**（保留）
  - 触发：只有 1 轮的对话超过 40%，对话 >10 个。
  - 升级：超过 70%。
  - 信号：`by_session[s].len() == 1`。
  - 阈值来源：**上游默认**。`maxAbandonRate 0.4 / minSample 10` 与上游一致。
  - 依据：OpenAI 同一观点——单轮对话意味着没有追问和验证。

- **`mega-sessions` 超长对话**（保留）
  - 触发：存在 ≥50 轮的对话。
  - 升级：≥3 个。
  - 信号：`by_session[s].len() >= 50`。
  - 阈值来源：**上游默认**。`maxMessages 50` 与上游一致。
  - 依据：OpenAI「Using one chat for an entire project… leads to bloated context and worse results over time」。

- **`compaction-storms` 上下文反复压缩**（从 context 组移入）
  - 触发：单个对话压缩 ≥4 次。
  - 升级：≥3 个对话。
  - 信号：`data.compactions[s] >= 4`。
  - 阈值来源：**本插件自定**。上游无此规则，是本插件为 ZCode 适配时新增。「≥4 次」没有依据。
  - 依据：Anthropic「`/compact` 本身就是一次大请求」；OpenAI「一个对话只做一件事」。

- **`runaway-context-growth` 上下文持续膨胀**（降权，从 context 组移入）
  - 触发：8 轮以上的对话，末轮输入比首轮增长 ≥80% 且超过 5 万 token。
  - 升级：不升级（已降权）。
  - 信号：`turns[i].max_input`。
  - 阈值来源：**本插件自定**。上游无此规则，是本插件为 ZCode 适配时新增。「≥80% 且 >5 万 token」没有依据。
  - 依据：Anthropic 明确说 1M 窗口下很少耗尽上下文，膨胀本身不是问题，溢出才是——所以降为「提示」并取消升级。

- **`agent-mode-for-asks` 连续短问占用智能体**（改判）
  - 触发：连续 ≥3 条都是「<80 字、零工具、未取消」的提示，出现 ≥5 段。
  - 升级：≥10 段。
  - 信号：按会话顺序扫描 `eff < 80 && tools == 0 && !cancelled` 的连续段。
  - 阈值来源：**上游改值**。上游 `maxMessageLength 80 / minSample 10 / maxRatio 0.15`。改为「连续 ≥3 条」是本草案的改判，连续段门槛没有依据。
  - 依据：Anthropic「`/btw` 问小问题不进历史」；OpenAI「Codex isn't a one-off assistant」。单条短问是正常的，连续才是模式。

- **`broken-flow-state` 专注被打断**（保留）
  - 触发：≥3 轮的对话中，心流得分为浅层或碎片化的超过 60%，至少 5 个。
  - 升级：超过 80%。
  - 信号：`flow_score(a, s) < 45`。
  - 阈值来源：**上游默认**。`rapidFollowupSec 30 / sessionMinReqs 3 / shallowScore 25 / lowScoreRate 0.6 / minDays 5` 与上游一致；心流公式本身是上游设计，本插件已把延迟阶梯放大 6 倍以适配智能体。
  - 依据：沿用现行公式，不动。

- **`frustration-signals` 情绪化追问**（保留，从 prompt 组移入；合并 `caps-lock`）
  - 触发：带情绪词的提示 ≥2 次。
  - 升级：≥8 次。
  - 信号：`is_frustrated(text) || is_shouting(text)`。
  - 阈值来源：**上游默认**。`capsRate 0.4 / minWords 3 / minReqs 2` 与上游一致。合并 `caps-lock` 是本草案的处置。
  - 依据：和模型能力无关，是沟通效率问题。`caps-lock` 并入——全大写本质是情绪表达。

- **`profanity` 提示中有粗话**（保留，从 prompt 组移入）
  - 触发：≥1 次。
  - 升级：≥4 次。
  - 信号：`is_profane(text)`。
  - 阈值来源：**上游默认**。`minReqs 1` 与上游一致。
  - 依据：同上。

- **`verbose-output` 短问题换来超长回答**（保留，从 prompt 组移入）
  - 触发：<200 字的提示得到 >5000 输出 token 的占比 >10%，样本 ≥11 条。
  - 升级：>20%。
  - 信号：`eff < 200 && turns[i].max_output > 5000`。
  - 阈值来源：**上游默认**。`minCompletionTokens 5000 / maxMessageLength 200 / minSample 10 / maxRatio 0.1` 与上游一致。
  - 依据：模型会按字面理解请求；Anthropic 说「Claude tends to read a request conservatively」，反过来不说明长度就会写长。

- **[正向] `focused-sessions` 对话聚焦**
  - 加分：3–20 轮的对话占 ≥60%，样本 ≥5 个对话。
  - 信号：`3 <= by_session[s].len() <= 20`。
  - 阈值来源：**未校准**。本草案新增。3–20 轮、≥60% 的门槛没有依据。
  - 依据：OpenAI「one chat per coherent outcome」的正向面。

## 4. 模型专属建议（不进评分，只做提示）

以下建议**只对特定模型成立**，没有普适性，所以不扣分也不加分，只在对应模型的「AI 点评」里作为附注出现：

- **DeepSeek**：思考模式下 `temperature` 不生效，不要在提示里要求「随机一点」或「确定一点」。
- **Claude**：`ultrathink` 仍然有效（单次深度推理），但 `think hard` / `be thorough` 已是普通文本。`be ambitious` 可以扩大范围——Claude 默认会做「满足请求的最小东西」。
- **GPT / Codex**：推理模型不需要「think step by step」，也不需要 few-shot——先用零样本，不够再加示例。
- **Gemini / Antigravity**：调试 UI 问题时直接贴截图，比文字描述有效。
- **Qwen**：Qwen Code 的官方规则文件强调「Simplicity First」——不要超出要求的范围，不要为单次使用做抽象。这更适合作为**项目说明文件的模板**，而不是对用户的评分。

## 5. 落地顺序

分三步，每步都能独立上线：

1. **第一步（低风险，约 1 天）**：退出 15 条可评估规则（官方否定 1、官方弱化 2、缺乏依据 5、用户决定 7），删掉 `UNSUPPORTED` 常量里全部 9 条「无法评估」规则；分值从 −25/−12/−5 回到上游的 −12/−7/−3；`yolo-mode` 改文案。不动数据层，只改 `RULES` / `UNSUPPORTED` 常量和 `group_scores`，UI 去掉 `unsupported` 状态。**这一步会让所有用户分数明显变高**，必须配合 `schemaVersion` 一起上。
2. **第二步（中风险，约 2–3 天）**：改判 7 条（`no-verification`、`blind-recancel`、`vague-bug-report`、`repeat-corrections`、`stale-session`、`agent-mode-for-asks`、`repeated-prompts`）。需要新增 5 个正则辅助函数（`is_bug_report`、`has_error_text`、`has_expected`、`has_redirect`、`has_correction`），补单元测试。
3. **第三步（高风险，约 3–4 天）**：重组分组（prompt/hygiene/review/tools/context → task/verify/rules/session）。涉及 `GROUPS` 常量、`GroupScore` 结构、UI 的 `groupNameOf`。**正向加分建议暂缓**——它没有先例，等前两步跑过一轮、看过真实数据再决定要不要做。

**分组重组会改变综合分的含义**，前后分数不可比。建议在分组重组的版本里把 `CoachInsights` 加一个 `schemaVersion` 字段，UI 据此显示「评分标准已更新」。

## 5.1 让阈值变得可信的唯一路径

上面所有「未校准」「本插件自定」「上游改值」的标注，都指向同一件事：**这些数字需要用真实数据校准，而目前没做过**。上游的设计其实给了这条路——规则是带 `thresholds` 的 markdown 文件，有 Rule Editor 和阈值滑块。本插件把阈值硬编码进了 Rust 常量。

如果要让评分从「我拍的」变成「可信的」，有两步：

- **短期**：把每条规则的阈值来源在 UI 上标出来（见第 3 节）。用户看到「40 个工具」旁边写着「本插件自定」，就不会把它当硬标准。
- **中期**：把阈值挪进配置，让用户可以调。这样阈值就从「草案定的」变成「用户认的」，而且用户调整的数据本身可以反过来作为校准依据。

## 6. 规则数量汇总

| 组 | 扣分规则 | 正向规则 | 合计 |
|---|---|---|---|
| task 任务交代 | 6 | 0 | 6 |
| verify 验证闭环 | 7 | 1 | 8 |
| rules 规则沉淀 | 5 | 2 | 7 |
| session 会话节奏 | 9 | 1 | 10 |
| **合计** | **27** | **4** | **31** |

现行 39 条可评估 + 9 条无法评估 → 新 31 条（27 扣分 + 4 正向），分四组。原 9 条「无法评估」规则全部退役，`UNSUPPORTED` 常量删除。

退出评分的现行规则共 **24 条**：39 条可评估里退出 15 条（官方否定 1、官方弱化 2、缺乏依据 5、用户决定 7），加上 9 条原「无法评估」全部退役。另有 2 条改名（旧 id 不再出现），所以旧 id 消失共 26 个。

**阈值来源分布**（31 条）：

| 来源 | 条数 | 说明 |
|---|---|---|
| 上游默认 | 14 | 有出处，上游未解释 |
| 上游改值 | 6 | 本草案或本插件改过 |
| 未校准 | 6 | 本草案新增：全部 4 条正向 + `vague-bug-report`、`blind-recancel` |
| 本插件自定 | 3 | 上游无此规则 |
| 官方数字（部分） | 2 | 原则有依据，门槛仍是草案定的 |

只有 2 条沾到官方数字，而且都只是部分。（以上分布已用脚本从第 3 节逐条数出。）

## 7. 来源

**习惯依据**（「为什么这条重要」）——全部为一手官方文档，调研日期 2026-11-29：

- Anthropic, [Claude Code Best Practices](https://code.claude.com/docs/en/best-practices)——含「What you can stop doing」表，是「官方否定」和「官方弱化」的依据。
- Anthropic, [Memory](https://code.claude.com/docs/en/memory)——CLAUDE.md 200 行上限、「纠正两次就写下来」。
- OpenAI, [Codex Best Practices](https://developers.openai.com/codex/learn/best-practices)——四要素（Goal / Context / Constraints / Done when）、常见错误清单。
- OpenAI, [Reasoning best practices](https://developers.openai.com/api/docs/guides/reasoning-best-practices)——推理模型不需要 CoT 提示、先零样本。
- Google, [Antigravity CLI Best Practices](https://antigravity.google/docs/cli/best-practices)——验证循环、Explore-plan-execute、`esc` 纠偏。
- DeepSeek, [思考模式](https://api-docs.deepseek.com/zh-cn/guides/thinking_mode)、[上下文硬盘缓存](https://api-docs.deepseek.com/zh-cn/guides/kv_cache)。
- 阿里, [Qwen Code 仓库 AGENTS.md](https://github.com/QwenLM/qwen-code/blob/main/AGENTS.md)。

**阈值与分值来源**——全部来自 `microsoft/AI-Engineering-Coach @ e8e2eec`：

- 分值：`src/core/detectors/scoring.ts` 的 `SEVERITY_PENALTIES = { high: 12, medium: 7, low: 3 }`。裸常量，无注释。
- 阈值：`src/core/rules/<rule-id>.md` 各文件的 `thresholds:` 字段。
- 上游 README 自述：「open-source community effort by Microsoft employees, not an official Microsoft product, provided as-is with no warranties or guarantees」。仓库里没有任何校准、评测或研究文档。

**未采用**二手来源（博客、第三方总结），避免转述失真。
