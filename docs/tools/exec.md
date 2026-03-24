# Exec Tool 详细设计文档（面向 Rust 重构）

本文档描述当前仓库中 `exec` 工具的行为、接口、依赖边界、状态机、安全模型与可迁移约束，目标是为后续用 Rust 重构该工具提供一份可以直接指导设计与实现的说明书。

本文档聚焦的对象不是底层通用 `process/exec.ts` 封装，而是暴露给 Agent/LLM 的 `exec` 工具及其伴生的 `process` 工具、审批模型和 node-host 落地执行链路。

---

## 1. 目标与范围

`exec` 工具的职责不是“运行一个 shell 命令”这么简单，而是一个完整的命令执行子系统，包含以下能力：

- 统一的 Agent Tool 对外接口
- shell 命令执行
- sandbox / gateway / node 三种执行 host 路由
- `elevated` 提权模式
- allowlist 与审批流
- PTY 与非 PTY 两类运行模式
- 后台会话与输出轮询
- 命令输出聚合、截断与 tail
- node-host 远端执行协议兼容
- 与配置系统、会话系统、heartbeat/system-event 的联动

后续 Rust 版本如果想做到“行为等价替换”，至少要覆盖上面这些能力。

---

## 2. 当前代码位置与职责分布

当前 `exec` 相关逻辑分散在以下文件中：

- `src/core/openclaw/agents/bash-tools.exec.ts`
  - `exec` 工具主实现
  - 参数 schema
  - host 路由
  - 提权、审批、allowlist 判定
  - 实际进程启动
  - 背景化与结果返回

- `src/core/openclaw/agents/bash-tools.process.ts`
  - `process` 工具
  - 后台 session 的 `list/poll/log/write/send-keys/submit/paste/kill/clear/remove`

- `src/core/openclaw/agents/bash-process-registry.ts`
  - 运行中 session / 已完成 session 注册表
  - 输出缓存
  - session TTL 回收

- `src/core/openclaw/agents/bash-tools.shared.ts`
  - sandbox env/workdir 处理
  - kill process tree
  - 通用文本分块与日志切片

- `src/core/openclaw/infra/exec-approvals.ts`
  - 审批配置文件结构
  - allowlist 解析与持久化
  - safe bins
  - shell allowlist 分析
  - `requiresExecApproval` 判定

- `src/core/openclaw/agents/pi-tools.ts`
  - 工具装配入口
  - 将 `exec` 和 `process` 注入到 Agent tool 列表
  - 合并全局/agent/sandbox 配置

- `src/core/openclaw/node-host/runner.ts`
  - `host=node` 的实际落地执行端
  - `system.run` 兼容语义
  - node 侧 allowlist / approval enforcement
  - `exec.finished` / `exec.denied` 事件上报

建议 Rust 重构时，不要把这些职责继续堆在单文件里，而是拆成明确的模块边界。

---

## 3. 对外能力模型

### 3.1 工具关系

当前运行时里，`exec` 和 `process` 是一对配套工具：

- `exec`
  - 发起执行
  - 决定同步返回还是转为后台 session
  - 返回一次性结果、运行中状态、或审批等待状态

- `process`
  - 管理已经后台化的 `exec` session
  - 拉取增量输出
  - 查看完整日志
  - 向 stdin 写入
  - 发送按键、paste、kill、remove

对 Rust 版本来说，这意味着不能只重写“跑命令”函数，必须把 session 管理一并设计。

### 3.2 注册方式

`createOpenClawCodingTools()` 会把上游默认的 `bash/exec` 工具移除，再插入本仓库自定义的 `execTool` 和 `processTool`。

这说明：

- Rust 版本需要保留同名工具 `exec`
- 也需要保留同名伴生工具 `process`
- 参数和结果格式最好保持兼容，否则会影响模型工具调用与 UI 展示

### 3.3 工具定义的三层结构

当前系统里，“tool 的定义”实际上分成三层：

#### 第一层：运行时工具对象定义

这是最底层、最真实的 tool 定义，直接决定：

- tool 名称
- 参数 schema
- 返回结构
- 实际执行逻辑

对 `exec` 来说，就是 `createExecTool()` 返回的 `AgentTool<any, ExecToolDetails>`。

这一层的核心字段是：

- `name`
- `label`
- `description`
- `parameters`
- `execute`

Rust 重构如果要保持兼容，这一层必须做到行为等价。

#### 第二层：工具装配与策略过滤

工具并不是定义完就原样暴露给模型，而是还要经过：

- 工具集合装配
- alias 归一化
- tool group 展开
- profile allow/deny
- provider/agent/group/sandbox/subagent 级过滤
- owner-only 过滤

这层的关键点是：

- `bash` 会被归一成 `exec`
- `apply-patch` 会被归一成 `apply_patch`
- `exec` 与 `process` 同属 `group:runtime`
- `coding` profile 默认会包含 `group:runtime`

因此，Rust 版本如果只复制 `exec` 的底层执行逻辑，但没有理解这层策略过滤，运行时可见性仍然可能和现在不同。

#### 第三层：prompt 中给模型看的工具说明

模型实际“知道有哪些工具、该怎么理解这些工具”，靠的是 system prompt 中的 Tooling 段，而不是仅靠 runtime 注册。

这一层会定义：

- tool 对模型显示的顺序
- 每个 tool 的一句话 summary
- 名称大小写要求
- 当前 session 实际启用的 tool 列表
- 对某些 tool 的额外使用约束

也就是说：

- 第一层决定“工具能不能跑”
- 第二层决定“工具能不能被当前 session 看见”
- 第三层决定“模型如何理解并调用它”

Rust 重构时，这三层都要纳入兼容范围。

### 3.4 `exec`/`process` 在工具策略系统中的定义

除了工具对象本身，`exec` 还在 tool policy 系统里有一层静态定义。

#### 1. 名称别名

当前 alias 规则里：

- `bash -> exec`
- `apply-patch -> apply_patch`

这意味着：

- 旧配置或旧 prompt 提到 `bash`，内部会被当作 `exec`
- Rust 版本如果去掉这个 alias，可能会破坏旧配置兼容性

#### 2. Tool Group

当前 group 定义里：

- `group:runtime = ["exec", "process"]`

这意味着：

- 任何允许 `group:runtime` 的地方，都会同时放开 `exec` 与 `process`
- 对 `exec` 的兼容不能脱离 `process`

#### 3. Tool Profile

当前 `coding` profile 默认允许：

- `group:fs`
- `group:runtime`
- `group:sessions`
- `group:memory`
- `image`

这说明在典型 coding agent 场景里，`exec`/`process` 是默认核心能力，而不是附加能力。

#### 4. Owner-only 过滤

当前 owner-only 名单不包含 `exec`，所以 `exec` 本身不是 owner-only tool。

但它仍然可能被更上层 policy 过滤掉。

#### 5. 对 Rust 设计的影响

Rust 重构时，建议把“工具运行时定义”和“工具 policy 元数据”分开：

- `exec_runtime`
  - 真正执行命令

- `exec_policy_meta`
  - 提供 canonical name、aliases、group membership、profile membership

否则未来在 TS/Rust 双栈共存时，很容易出现工具行为和 tool policy 脱节。

### 3.5 Tool Display 元数据

除了 runtime 与 prompt，UI 层还有一份 tool display 元数据：

- `exec`
  - title: `Exec`
  - detailKeys: `["command"]`

- `process`
  - title: `Process`
  - detailKeys: `["sessionId"]`

这层通常不参与执行逻辑，但会影响：

- tool bubble 展示
- UI 中显示的标题和摘要字段

Rust 重构时如果需要替换 tool result 结构，最好同时核对这层，避免出现 UI 虽然还能渲染，但细节字段丢失的情况。

### 3.6 Tool Prompt 的定义方式

当前“tools prompt”不是写死在 `prompts/TOOLS.md` 中，而是主要由 `agents/system-prompt.ts` 动态生成。

这一层包含几个关键机制：

#### 1. 固定 summary 字典

system prompt 中有一份 `coreToolSummaries`，为核心工具提供一句话摘要。

其中：

- `exec: Run shell commands (pty available for TTY-required CLIs)`
- `process: Manage background exec sessions`

这说明：

- 模型对 `exec` 的第一印象来自这句 summary
- Rust 重构时若修改语义，最好同步更新 summary

#### 2. 固定展示顺序

tool 在 prompt 中不是任意顺序输出，而是通过 `toolOrder` 控制顺序。

`exec` 和 `process` 都被放在基础文件工具之后、web/browser 工具之前。

这个顺序本身就是一种引导：

- `exec` 被归类为基础 coding/runtime 工具
- `process` 被紧跟在 `exec` 后面，暗示两者是配套能力

#### 3. 按当前 session 真实可用工具动态生成

prompt 不会无条件把所有工具都告诉模型，而是使用当前 session 的 `toolNames` 生成：

- `Tool availability (filtered by policy):`
- `Tool names are case-sensitive. Call tools exactly as listed.`

这意味着 prompt 层明确强调了两件事：

- 工具是否出现，取决于 policy 过滤结果
- 工具名必须精确匹配

#### 4. 允许外部工具 summary 注入

除了内置 `coreToolSummaries`，系统还支持 `toolSummaries` 注入额外 summary。

所以从架构上讲，tool prompt 不是纯静态文本，而是：

- 固定模板
- 加上 runtime tool list
- 加上可选外部 summary

#### 5. fallback 文案

如果某些标准 tool line 生成失败，system prompt 里还有一套 fallback 文案，会显式列出：

- `exec`: run shell commands
- `process`: manage background exec sessions

这说明 prompt 兼容层是“多路兜底”的，而不是单一模板。

### 3.7 `TOOLS.md` 的真实语义

名字上容易误导的一点是：`TOOLS.md` 不是系统真正的 tool registry。

当前仓库里的 `prompts/TOOLS.md` 与 `prompts/TOOLS.dev.md` 的语义更接近：

- 用户或本地环境的工具备注
- 外部工具如何使用的提示
- 环境特定信息

而不是：

- 定义有哪些 tool
- 决定 tool 是否可用
- 决定参数 schema

system prompt 里甚至明确写了：

- `TOOLS.md does not control tool availability; it is user guidance for how to use external tools.`

所以在 Rust 重构里必须严格区分两件事：

#### 1. Tool definition

真正定义 tool 的地方是：

- `createExecTool()`
- `createProcessTool()`
- `createOpenClawCodingTools()`
- `tool-policy.ts`
- `system-prompt.ts` 中的 tooling 描述

#### 2. Tool notes / user guidance

`TOOLS.md` 只是在 prompt 上给模型补充“如何使用本地外部工具”的上下文。

这层内容：

- 可以保留
- 可以扩展
- 但不应该被 Rust 版当作 tool schema 或 capability source

### 3.8 Prompt 模式对 Tool Prompt 的影响

当前 system prompt 支持三种 `PromptMode`：

- `full`
- `minimal`
- `none`

它们会影响 tool prompt 的完整程度：

#### `full`

- 包含完整 Tooling 段
- 包含 Skills、Memory、Messaging、Workspace 等完整说明

#### `minimal`

- 用于 subagent
- 仍保留核心 Tooling / Workspace / Runtime 信息
- 但会省略大量高层说明

#### `none`

- 几乎只保留最基础身份行

这意味着如果 Rust 重构将来接手 prompt 生成，不能假设永远只有一套 tool prompt 模板。

### 3.9 Rust 重构需要兼容的 Prompt 层约束

如果 Rust 版本希望完全接管 tool 定义相关逻辑，建议至少保留以下 prompt 兼容约束：

- `exec` / `process` 的工具名不变
- `exec` / `process` 的一句话 summary 语义不应突变
- “Tool availability (filtered by policy)” 的认知模型不变
- “Tool names are case-sensitive” 的要求不变
- `TOOLS.md` 继续只作为 user guidance，不参与 capability source of truth

否则即便执行层兼容，模型的调用行为也可能发生明显漂移。

---

## 4. `exec` 工具的公开接口

### 4.1 参数 schema

当前 `exec` 工具公开的参数如下：

```ts
{
  command: string;
  workdir?: string;
  env?: Record<string, string>;
  yieldMs?: number;
  background?: boolean;
  timeout?: number;
  pty?: boolean;
  elevated?: boolean;
  host?: "sandbox" | "gateway" | "node" | string;
  security?: "deny" | "allowlist" | "full" | string;
  ask?: "off" | "on-miss" | "always" | string;
  node?: string;
}
```

字段语义：

- `command`
  - 必填，完整 shell command 字符串

- `workdir`
  - 工作目录
  - 若无效会 fallback，并产生 warning

- `env`
  - 环境变量增量覆盖
  - 在 `host=gateway/node` 时会被额外安全校验

- `yieldMs`
  - 允许同步等待的时间窗口
  - 超过后会转入后台 session 并立即返回 `running`

- `background`
  - 若为 `true`，会立即后台化，相当于 `yieldMs = 0`

- `timeout`
  - 超时时间，单位秒
  - 超时后 kill 进程，并将结果标记为失败

- `pty`
  - 要求用 PTY 执行
  - 适合需要 TTY 的 CLI / 交互式工具 / coding agent

- `elevated`
  - 请求 host 上的提权执行
  - 实际效果受 `tools.elevated` 与 sender allowFrom 限制

- `host`
  - 期望执行位置
  - 支持 `sandbox`、`gateway`、`node`

- `security`
  - 安全模式
  - `deny`：完全禁止
  - `allowlist`：必须通过 allowlist 或审批
  - `full`：完全放行

- `ask`
  - 审批模式
  - `off`：不询问
  - `on-miss`：allowlist miss 时询问
  - `always`：永远询问

- `node`
  - `host=node` 时指定 node id/name

### 4.2 返回结构

`exec` 并不是只返回 stdout 文本，而是返回结构化的 `ExecToolDetails`，分为三类：

#### 1. 运行中

```ts
{
  status: "running";
  sessionId: string;
  pid?: number;
  startedAt: number;
  cwd?: string;
  tail?: string;
}
```

用于命令被后台化后的即时响应。

#### 2. 已完成 / 失败

```ts
{
  status: "completed" | "failed";
  exitCode: number | null;
  durationMs: number;
  aggregated: string;
  cwd?: string;
}
```

#### 3. 审批等待

```ts
{
  status: "approval-pending";
  approvalId: string;
  approvalSlug: string;
  expiresAtMs: number;
  host: "sandbox" | "gateway" | "node";
  command: string;
  cwd?: string;
  nodeId?: string;
}
```

Rust 版本建议直接把它建模成 `enum ExecToolDetails`，而不是松散 JSON。

---

## 5. 默认配置与覆盖规则

### 5.1 配置项

当前 `tools.exec` 配置支持：

- `host`
- `security`
- `ask`
- `node`
- `pathPrepend`
- `safeBins`
- `backgroundMs`
- `timeoutSec`
- `approvalRunningNoticeMs`
- `cleanupMs`
- `notifyOnExit`
- `applyPatch`

### 5.2 配置来源层级

当前 `exec` 的有效参数来自多层合并：

1. 全局配置 `cfg.tools.exec`
2. 当前 agent 的 `tools.exec`
3. 创建工具时传入的 `options.exec`
4. 单次 tool call 的 `args`

其中并非所有字段都允许 runtime 任意覆盖：

- `host`
  - 如果未开启 `elevated`
  - tool call 里的 `host` 不能任意突破配置绑定

- `security`
  - 最终取更保守的一侧，使用 `minSecurity`

- `ask`
  - 最终取更严格的一侧，使用 `maxAsk`

这代表 Rust 版本不能只做“后者覆盖前者”，而要保留现在这种安全优先的合并策略。

---

## 6. 执行路径总览

当前 `exec` 的核心分流如下：

```text
tool call
  -> 解析默认值
  -> 判定 elevated
  -> 解析 host / security / ask
  -> 解析 workdir / env
  -> 按 host 分流
       - sandbox
       - gateway
       - node
  -> 可能进入 approval-pending
  -> 启动执行
  -> 同步返回 completed/failed 或后台化返回 running
```

---

## 7. `elevated` 语义

### 7.1 作用

`elevated` 不是简单的 `sudo`，而是“请求脱离 sandbox，在 host 上执行，并应用单独的提权 gate 规则”。

### 7.2 关键行为

- 若 `elevated` 不可用，直接报错
- 若 `elevated` 被启用：
  - `host` 被强制改为 `gateway`
  - 如果默认提权级别是 `full`
    - `security` 变为 `full`
    - `ask` 变为 `off`
    - 可绕过审批
  - 如果默认提权级别是 `ask`
    - 仍然走 host 执行，但保留审批语义

### 7.3 Rust 设计建议

建议将提权结果建模为：

```rust
enum ElevatedMode {
    Off,
    Ask,
    Full,
}
```

然后用单独的 `resolve_elevated_mode()` 统一产出：

- 是否允许
- 最终 host
- 是否绕过审批
- 最终 security / ask

这样可以把当前 TS 里分散的分支显式收敛。

---

## 8. host=sandbox 执行路径

### 8.1 目的

在 Docker sandbox 容器内执行命令。

### 8.2 环境构造

`buildSandboxEnv()` 会构造一个新的 env：

- `PATH = DEFAULT_PATH`
- `HOME = containerWorkdir`
- 合并 `sandbox.env`
- 合并 `params.env`

### 8.3 workdir 解析

`resolveSandboxWorkdir()` 会：

- 校验目标路径是否在 sandbox workspace root 内
- 若合法，映射成容器内 workdir
- 若不合法或不存在，fallback 到 sandbox workspace，并记 warning

### 8.4 启动方式

使用：

```text
docker exec -i [-t] -w <containerWorkdir> -e K=V ... <container> sh -lc "<command>"
```

注意点：

- `pty=true` 时会加 `-t`
- PATH 不直接插入 shell 命令，而是借助 `OPENCLAW_PREPEND_PATH`
- 这样做是为了避免 login shell 覆盖 PATH

### 8.5 Rust 设计建议

建议将 sandbox 执行收敛到 `DockerExecBackend`：

- 输入：
  - command string
  - resolved host workdir
  - resolved container workdir
  - env
  - tty flag

- 输出：
  - `SpawnHandle`
  - stdout/stderr stream
  - pid metadata

---

## 9. host=gateway 执行路径

### 9.1 目的

在当前机器宿主环境执行命令。

### 9.2 额外安全要求

若 `host != sandbox`，则 `params.env` 需要先过 `validateHostEnv()`。

禁止项包括：

- `LD_PRELOAD`
- `LD_LIBRARY_PATH`
- `DYLD_*`
- `NODE_OPTIONS`
- `PYTHONPATH`
- `BASH_ENV`
- `ENV`
- 自定义 `PATH`

本质原因：

- 防止宿主执行时被环境变量注入
- 防止 PATH 劫持

### 9.3 login shell PATH 补全

若 `host=gateway` 且调用方未显式传 `PATH`，系统会从 login shell 中探测 PATH，再 prepend 到 env。

这个行为是兼容性特性，不是安全特性。Rust 版本如果省掉它，容易出现“同一条命令 TS 版能跑，Rust 版找不到 binary”的兼容回归。

### 9.4 allowlist / 审批流

gateway 路径是当前最复杂的部分之一：

1. 读取审批配置 `resolveExecApprovals(agentId, { security, ask })`
2. 得到 host 上最终 `hostSecurity` 与 `hostAsk`
3. 用 `evaluateShellAllowlist()` 分析整条 shell command
4. 计算：
   - `analysisOk`
   - `allowlistSatisfied`
   - `allowlistMatches`
5. 用 `requiresExecApproval()` 判定是否需要审批

### 9.5 审批命中时的行为

若需要审批：

- 立即返回 `approval-pending`
- 异步发起 `exec.approval.request`
- 若审批通过，再异步启动真正执行
- 执行期间通过 system event + heartbeat 向上层发送：
  - `Exec running ...`
  - `Exec finished ...`
  - `Exec denied ...`

也就是说，审批后的 gateway 执行不是原始 tool call 挂起等待，而是“先返回，再通过系统事件回传结果”。

这是 Rust 重构里非常容易漏掉的语义差异。

### 9.6 未审批直接执行时的行为

如果不需要审批：

- 若 `security=allowlist` 且 allowlist 不满足，直接报错
- 若命中 allowlist，会记录 `lastUsedAt/lastUsedCommand/lastResolvedPath`
- 然后进入本地执行

---

## 10. host=node 执行路径

### 10.1 目的

通过 gateway 把命令投递到远端 paired node 执行。

### 10.2 前置检查

当前逻辑会检查：

- `hostSecurity !== deny`
- 若配置中绑定了 node，则不允许 tool call 覆盖成其他 node
- 至少存在一个 paired node
- 若多个 node 且未指定 node，则报错
- 目标 node 必须支持 `system.run`

### 10.3 命令表示

在本端 `exec` 工具中，shell string 会先变成 node 侧可执行的 argv：

- 原始输入保留为 `rawCommand`
- 投递执行用 `command: argv`

这点很重要，因为 node-host 在 allowlist 分析时会优先使用 `rawCommand`，否则退回到 argv 分析。

### 10.4 审批语义

如果需要审批：

- 本端返回 `approval-pending`
- 异步调用 `exec.approval.request`
- 审批结果出来后，再发 `node.invoke`

### 10.5 node 侧仍会再次 enforce

即便本端已经判断 allowlist / approval，node-host 侧仍会再次做：

- security 检查
- ask 检查
- allowlist 分析
- allowlist miss 拒绝
- `allow-always` 写入 allowlist

这说明当前系统是“双端 enforce”，而不是“前端判断、后端盲执行”。

Rust 版本若只迁移发起端，不迁移 node-host，对行为仍然只能做到半兼容。

---

## 11. node-host 的 `system.run` 协议语义

### 11.1 请求语义

node-host 接收到的 `system.run` 参数包含：

- `command: string[]`
- `rawCommand?: string`
- `cwd?: string`
- `env?: Record<string, string>`
- `timeoutMs?: number`
- `agentId?: string`
- `sessionKey?: string`
- `approved?: boolean`
- `approvalDecision?: "allow-once" | "allow-always"`
- `runId?: string`

### 11.2 node-host 的关键行为

node-host 收到请求后会：

1. 加载配置
2. 合并 agent 级 `tools.exec`
3. 读取审批文件
4. 分析 allowlist
5. 判定 `requiresAsk`
6. 若未批准则返回 `SYSTEM_RUN_DENIED`
7. 若 `allow-always` 则落盘 allowlist
8. 调用底层 `runCommand()`
9. 上报 `exec.finished` 或 `exec.denied`

### 11.3 macOS 特殊路径

在 macOS node 上，还有一条额外分支：

- 优先尝试 companion app exec host
- 不可用时，依据配置决定是否 fallback

这部分如果 Rust 版本只是做 gateway 侧 exec，可以先不迁移；但如果要替换 node-host，需要单独保留平台抽象层。

---

## 12. allowlist 与审批模型

### 12.1 审批文件结构

当前审批文件 `ExecApprovalsFile` 大致如下：

```json
{
  "version": 1,
  "socket": {
    "path": "...",
    "token": "..."
  },
  "defaults": {
    "security": "deny | allowlist | full",
    "ask": "off | on-miss | always",
    "askFallback": "deny | allowlist | full",
    "autoAllowSkills": false
  },
  "agents": {
    "*": {
      "security": "allowlist",
      "ask": "on-miss",
      "allowlist": [
        {
          "id": "...",
          "pattern": "/usr/bin/git",
          "lastUsedAt": 0,
          "lastUsedCommand": "git status",
          "lastResolvedPath": "/usr/bin/git"
        }
      ]
    },
    "agent-id": {
      "security": "full",
      "ask": "off",
      "allowlist": [
        {
          "id": "...",
          "pattern": "/usr/bin/make",
          "lastUsedAt": 0
        }
      ]
    }
  }
}
```

### 12.2 解析规则

审批配置解析有三层：

1. `defaults`
2. `agents["*"]`
3. `agents[agentId]`

其中 allowlist 是：

- wildcard allowlist
- agent allowlist

拼接合并，不是二选一覆盖。

### 12.3 askFallback

`askFallback` 是当前审批模型里一个很重要但容易被忽略的字段。

用途：

- 审批请求超时或无决策时
- 定义系统应该回落成什么行为

示例：

- `full`
  - 可按一次性放行理解

- `allowlist`
  - 允许继续依赖 allowlist 结果决定是否放行

- `deny`
  - 一律拒绝

Rust 版本如果缺少 `askFallback`，审批语义会和当前系统不兼容。

---

## 13. safe bins 与 shell 分析

### 13.1 safe bins

默认 safe bins 包含：

- `jq`
- `grep`
- `cut`
- `sort`
- `uniq`
- `head`
- `tail`
- `tr`
- `wc`

它们的放行条件不是“命令名匹配就行”，而是更严格：

- 必须能解析出可执行文件
- 参数不能明显像路径输入
- 参数不能引用 cwd 下实际存在的文件
- 本质上只允许“stdin-only”使用场景

也就是说，`grep foo file.txt` 和 `grep foo` 的安全判定不同。

### 13.2 `evaluateShellAllowlist()`

当前实现会对 shell command 做结构分析，而不是简单字符串包含：

- 解析命令段
- 在非 Windows 上识别链式命令：
  - `&&`
  - `||`
  - `;`
- 对每个 segment 独立做 allowlist 匹配

如果任何一个 segment 不满足 allowlist/safe-bin/skill-bin，整条命令就不满足。

### 13.3 Rust 设计建议

这块最好独立为纯函数模块，不要和进程执行耦合。

建议拆成：

- `command_parser`
- `allowlist_matcher`
- `approval_policy`

并为其建立大量表驱动测试。

因为这里最适合 Rust，也最值得先迁移。

---

## 14. 后台 session 模型

### 14.1 为什么需要 session

`exec` 允许执行长时间命令、交互式命令和持续输出命令，因此当前实现不是“一次性 wait + return”，而是带有后台会话模型。

### 14.2 session 核心字段

`ProcessSession` 关键字段包括：

- `id`
- `command`
- `scopeKey`
- `sessionKey`
- `stdin`
- `pid`
- `startedAt`
- `cwd`
- `aggregated`
- `tail`
- `pendingStdout`
- `pendingStderr`
- `exitCode`
- `exitSignal`
- `backgrounded`
- `truncated`

### 14.3 输出缓存模型

当前实现同时维护两套输出视图：

1. `aggregated`
  - 完整聚合输出，但会被 `maxOutputChars` 截断到尾部

2. `pendingStdout/pendingStderr`
  - 从上次 `poll` 之后新增的增量输出

也就是说：

- `poll` 看的是“增量”
- `log` 看的是“完整聚合”

这个区分很关键，Rust 版本不能只保留一个字符串 buffer。

### 14.4 生命周期

session 生命周期可以抽象为：

```text
Created
  -> ForegroundRunning
  -> BackgroundedRunning
  -> Exited
  -> FinishedCache
  -> Swept
```

其中：

- 未 background 的 session 退出后不会进入 finished cache
- 只有 backgrounded session 才会出现在 `process list`
- finished cache 会按 TTL 清理

### 14.5 TTL 与清理

已完成 session 的 TTL：

- 默认 30 分钟
- 最小 1 分钟
- 最大 3 小时

Rust 版本建议显式实现：

- `SessionRegistry`
- 后台 sweeper task
- TTL configurable

---

## 15. `process` 工具语义

`process` 是 `exec` 的操作面，当前动作包括：

- `list`
- `poll`
- `log`
- `write`
- `send-keys`
- `submit`
- `paste`
- `kill`
- `clear`
- `remove`

### 15.1 `list`

返回：

- 所有 background running session
- 所有 finished cached session

### 15.2 `poll`

返回“自上次 poll 以来的增量输出”，并在进程退出时带出退出状态。

### 15.3 `log`

按 `offset/limit` 对完整聚合日志做切片。

### 15.4 `write`

向 stdin 原样写入字符串，可选 EOF。

### 15.5 `send-keys`

面向 PTY 会话，支持按键序列编码。

### 15.6 `submit`

向 stdin 发送 `CR`。

### 15.7 `paste`

支持 bracketed paste。

### 15.8 `kill`

kill 活跃后台 session，并标记为失败。

### 15.9 `clear`

仅删除 finished session。

### 15.10 `remove`

无论 running / finished 都移除；若 running 会先 kill。

Rust 版本如果只迁移 `exec` 而不迁移 `process`，交互式命令就会退化。

---

## 16. PTY 与非 PTY 执行

### 16.1 PTY 场景

`pty=true` 时：

- 优先使用 `@lydell/node-pty`
- 若 PTY spawn 失败，会退回普通 spawn
- 会处理 DSR 请求并伪造 cursor position response

这说明当前 PTY 实现带有终端协议兼容补丁，而不是简单“有个 tty 就行”。

### 16.2 非 PTY 场景

普通 shell 执行会：

- 获取 shell 与 shell args
- spawn shell 执行 `command`
- 监听 stdout/stderr

### 16.3 Rust 设计建议

推荐抽象：

- `ExecBackend::spawn_shell()`
- `ExecBackend::spawn_pty()`

平台实现：

- Unix PTY 可考虑 `portable-pty` 或 `nix`
- Windows PTY 需要单独抽象

如果第一期只追求功能替换，可以先：

- 保留 PTY 为可选 feature
- 默认先实现非 PTY
- 用 feature gate 渐进接入 PTY

---

## 17. 超时、失败和通知语义

### 17.1 超时

超时后会：

- kill process tree
- 最终标记为失败
- `reason = Command timed out after N seconds`

### 17.2 失败语义

失败可能来源于：

- spawn error
- signal abort
- timeout
- allowlist miss
- security deny
- approval deny
- node invoke failure

### 17.3 后台退出通知

若 session 已后台化且 `notifyOnExit` 开启：

- 会生成 system event
- 会请求 heartbeat

这是为了把后台命令结束结果重新推回上层对话/会话系统。

Rust 版本若没有这层通知，用户表面上会看到“命令跑了，但没有回话”。

---

## 18. 当前实现中最适合 Rust 化的部分

从收益和风险比看，建议优先 Rust 化以下部分：

### 第一优先级

- 命令解析
- allowlist 判定
- 审批策略计算
- session 注册表
- 输出缓冲与截断

这些模块：

- 逻辑密集
- 分支多
- 非 UI
- 非平台绑定或平台绑定较弱
- 非常适合写成可测试的纯 Rust 库

### 第二优先级

- 普通非 PTY 进程执行
- timeout / kill tree
- gateway host backend

### 第三优先级

- PTY
- macOS app exec host
- node-host 侧完整替换

---

## 19. 推荐的 Rust 模块拆分

建议至少拆成以下模块：

### 19.1 `exec_types`

定义稳定数据结构：

- `ExecRequest`
- `ExecResult`
- `ExecToolDetails`
- `ExecHost`
- `ExecSecurity`
- `ExecAsk`
- `ApprovalDecision`
- `SessionId`

### 19.2 `exec_policy`

负责：

- 合并默认配置
- 计算最终 host/security/ask
- `elevated` 解析
- `requires_approval`

### 19.3 `exec_approvals`

负责：

- 审批文件读写
- allowlist entry 持久化
- wildcard / agent merge
- safe bins

### 19.4 `exec_parser`

负责：

- shell command 解析
- chain split
- segment 解析
- argv / raw shell 双表示

### 19.5 `exec_allowlist`

负责：

- allowlist candidate path 计算
- allowlist 匹配
- safe-bin 判定
- skill-bin 放行

### 19.6 `exec_runtime`

负责：

- spawn
- PTY / non-PTY backend
- stdout/stderr 采集
- timeout
- exit result

### 19.7 `exec_sessions`

负责：

- session registry
- pending output
- finished cache
- TTL sweeper

### 19.8 `exec_hosts`

负责 host backend 抽象：

- `SandboxBackend`
- `GatewayBackend`
- `NodeBackend`

### 19.9 `exec_bridge`

负责与现有 TS 运行时交互：

- N-API / FFI / sidecar IPC
- JSON schema 兼容转换
- error mapping

---

## 20. 推荐的数据模型

Rust 版本建议把当前松散布尔值和字符串组合收敛成明确类型。

示例：

```rust
enum ExecHost {
    Sandbox,
    Gateway,
    Node,
}

enum ExecSecurity {
    Deny,
    Allowlist,
    Full,
}

enum ExecAsk {
    Off,
    OnMiss,
    Always,
}

enum ExecStatus {
    Running,
    Completed,
    Failed,
    ApprovalPending,
}

enum ApprovalDecision {
    AllowOnce,
    AllowAlways,
    Deny,
}
```

再通过一个 `ResolvedExecPlan` 承载所有最终决策：

- original request
- resolved host
- resolved security
- resolved ask
- bypass approvals?
- resolved cwd
- resolved env
- backend type
- background policy

这样可显著降低 TS 现状里的分支散落问题。

---

## 21. 建议保留的兼容约束

Rust 重构时，建议明确列出不可破坏的兼容边界：

### 21.1 对模型层兼容

- 工具名仍为 `exec`
- 参数字段名不变
- 返回 status 枚举值不变

### 21.2 对 UI / tool bubble 兼容

- `running/completed/failed/approval-pending` 语义不变
- `sessionId` 仍可供 `process` 使用
- `approvalSlug` 仍能展示

### 21.3 对配置兼容

- `tools.exec.*` 字段名不变
- allowlist 文件格式尽量不变
- safe bins 默认值不变

### 21.4 对 node-host 协议兼容

- `system.run` 参数结构不变
- `exec.finished` / `exec.denied` 事件语义不变

### 21.5 对审批系统兼容

- `allow-once`
- `allow-always`
- `askFallback`
- allowlist usage record

都应保留。

### 21.6 对 Prompt 层兼容

- `exec` / `process` 在 system prompt 中的 summary 语义应基本保持一致
- `exec` 与 `process` 在 tooling 段里仍应被描述为一对配套工具
- `TOOLS.md` 仍应只提供 user guidance，而不是能力定义
- tool 名称的 canonical form、alias 行为和大小写调用约束应保持一致

---

## 22. 推荐的迁移顺序

### 阶段 1：纯逻辑抽离

先把以下逻辑做成 Rust library，并通过测试锁定行为：

- policy resolve
- approvals file parse/merge
- shell allowlist analysis
- safe bins

这一阶段不接管真实执行。

### 阶段 2：session 与 runtime

再迁移：

- session registry
- output buffering
- timeout / kill
- 普通 spawn backend

这一阶段先覆盖 `host=gateway` 非 PTY。

### 阶段 3：sandbox 与 node

再补：

- docker exec backend
- node invoke backend
- node-host 对端 enforcement

### 阶段 4：PTY 与平台特性

最后补：

- PTY
- Windows 特殊行为
- macOS companion app exec host

这是最稳妥的顺序，因为它优先替换“高价值、低耦合、可测”的核心。

---

## 23. 建议新增的测试矩阵

Rust 版本建议从一开始就建立下面的测试：

- command parser 单测
- allowlist match 单测
- chain command 单测
- safe bin 单测
- wildcard + agent approvals merge 单测
- ask/security 合并单测
- approval fallback 单测
- background session 生命周期单测
- pending output / aggregated output 差异单测
- timeout 单测
- process poll/log/write 单测
- node request mapping 单测

如果没有这些测试，Rust 重构非常容易做成“看起来更干净，但行为悄悄变化”。

---

## 24. 对当前 TS 实现的痛点总结

当前 TS 实现已经能工作，但从重构角度看存在几个明显痛点：

- 单文件职责过重
- 策略解析、执行、审批、通知耦合在一起
- host 分支深，嵌套多
- session 与执行逻辑交织
- gateway 与 node 语义有重复实现
- 字符串枚举与布尔组合较多，缺少强类型保护

这些问题都非常适合通过 Rust 的类型系统与模块边界来收敛。

---

## 25. Rust 重构的建议目标

一个理想的 Rust 版本，应该达到以下目标：

- 对外接口保持兼容
- 核心策略计算可纯函数化
- 运行时与策略层解耦
- session 生命周期显式可测
- host backend 抽象统一
- node 与 gateway 能共享更多 allowlist/approval 逻辑
- 错误类型清晰，可映射到现有 TS/UI 错误文本

如果只能选一个最重要目标，建议优先保证：

**策略层与执行层彻底解耦。**

因为这会直接决定后续维护成本和跨 host 复用能力。

---

## 26. 最小可行 Rust 替换方案

如果希望低风险启动，建议第一版不要“全量接管 exec 工具”，而是：

1. 先把审批与 allowlist 逻辑迁到 Rust
2. TS 保留工具包装、system event、heartbeat、gateway/node RPC
3. TS 通过 FFI/IPC 调用 Rust 做：
   - resolve plan
   - analyze allowlist
   - manage session state
4. 等行为稳定后，再迁移进程执行层

这种方案的优点是：

- 风险最可控
- 容易逐步替换
- 出问题时可快速回退

---

## 27. 文档结论

当前 `exec` 工具本质上是一个“命令执行控制平面 + 执行运行时”的组合体，而不是简单的 shell wrapper。

如果要用 Rust 重构，建议把目标拆成两部分：

1. 可纯函数化的策略与安全层
2. 带 session 的异步执行层

优先迁移前者，再逐步替换后者，会比一次性整块迁移更稳。
