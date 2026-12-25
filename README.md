
<p align="center">
  <img src="https://i.imgur.com/cbQpf3T.png" width="190" alt="Seth.rs">
</p>

<h1 align="center">Seth.rs</h1>

<p align="center">
  <strong>A Rust-based, Multi-agent Penetration Testing Orchestrator</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Language-Rust-orange?style=flat">
  <img src="https://img.shields.io/badge/Architecture-Event--Driven-blue?style=flat">
  <img src="https://img.shields.io/badge/Execution-Multi--Agent-purple?style=flat">
  <img src="https://img.shields.io/badge/State-Dual--Graph-9cf?style=flat">
  <img src="https://img.shields.io/badge/Concurrency-Tokio-blue?style=flat">
  <img src="https://img.shields.io/badge/Storage-PostgreSQL-336791?style=flat">
  <img src="https://img.shields.io/badge/Database-SQLx-orange?style=flat">
  <img src="https://img.shields.io/badge/Policy-Fail--Closed-red?style=flat">
  <img src="https://img.shields.io/badge/Scope-Enforced-critical?style=flat">
  <img src="https://img.shields.io/badge/Audit-Append--Only-lightgrey?style=flat">
  <img src="https://img.shields.io/badge/Evidence-Bound-green?style=flat">
  <img src="https://img.shields.io/badge/Proxy-Recording-blueviolet?style=flat">
  <img src="https://img.shields.io/badge/Testing-Authorized--Only-red?style=flat">
  <img src="https://img.shields.io/badge/License-Apache--2.0-blue?style=flat">
  <img src="https://img.shields.io/badge/Status-M0%20Skeleton-yellow?style=flat">
</p>

<p align="center">
  <a href="https://discord.gg/7rZ8fTzUdM">
    <img src="https://img.shields.io/badge/Discord-Join%20the%20Community-5865F2?logo=discord&logoColor=white">
  </a>
</p>

---

Seth.rs is a clean-room, Rust-native modular multi-agent penetration-testing framework built around event-driven orchestration, structured knowledge accumulation, policy-controlled execution, and evidence-backed assessment state.

The framework separates the representation of an engagement from the execution of individual testing actions. A shared asset graph models the environment under assessment; a per-task exploration graph records what was attempted, what was observed, how observations were derived, and which findings have been established. Anchors connect the two models without collapsing their distinct responsibilities.

A planner decomposes assessment objectives into actionable intents. A worker claims an intent, executes it through policy-gated skills backed by real tooling, and writes structured observations, assets, or findings back into the system. Graph mutations trigger subsequent planning cycles, allowing the framework to advance through uncovered testing directions until the objective is proven, exhausted, or constrained by execution policy and resource budgets.

Seth.rs is designed around concurrency, controlled autonomy, operational traceability, and explicit security boundaries.

**Current development status: M0 — workspace skeleton.**

The architecture described throughout this document is the intended system design and implementation direction. Not every subsystem described here is functional at the current milestone. See [Roadmap](#roadmap) for implementation status.

---

## Table of Contents

- [Design Philosophy](#design-philosophy)
- [System Architecture](#system-architecture)
- [Architectural Boundaries](#architectural-boundaries)
- [State Model: The Dual Graphs](#state-model-the-dual-graphs)
- [Graph Semantics and Invariants](#graph-semantics-and-invariants)
- [Execution Model](#execution-model)
- [Planner and Worker Responsibilities](#planner-and-worker-responsibilities)
- [Policy Control Plane](#policy-control-plane)
- [Scope Evaluation](#scope-evaluation)
- [Approval and Command Gating](#approval-and-command-gating)
- [Budgets and Resource Governance](#budgets-and-resource-governance)
- [Noise Governance](#noise-governance)
- [Untrusted-Output Boundary](#untrusted-output-boundary)
- [Evidence and Verification Model](#evidence-and-verification-model)
- [Recording Proxy and Traffic Replay](#recording-proxy-and-traffic-replay)
- [Persistence and Deployment](#persistence-and-deployment)
- [Configuration](#configuration)
- [CLI and Workspace](#cli-and-workspace)
- [Extensibility](#extensibility)
- [Security Properties and Threat Boundaries](#security-properties-and-threat-boundaries)
- [Clean-Room Boundary](#clean-room-boundary)
- [Repository Layout](#repository-layout)
- [Roadmap](#roadmap)
- [Development](#development)
- [License](#license)
- [Disclaimer](#disclaimer)

---

# Design Philosophy

Seth.rs is not a chat wrapper around a scanner, nor is it a monolithic exploit suite with an LLM bolted onto a collection of scripts.

It is an orchestration framework composed of several cooperating subsystems:

- A scheduler responsible for coordinating work and managing execution lifecycles.
- A planner responsible for interpreting engagement state and selecting uncovered directions.
- A worker system responsible for executing discrete testing intents.
- A policy engine responsible for enforcing scope, action restrictions, and approval requirements.
- A graph model responsible for representing discovered assets, observations, findings, and their relationships.
- A tool integration layer responsible for executing external security utilities and normalizing their outputs.
- An evidence subsystem responsible for capturing, binding, replaying, and verifying traffic evidence.
- A persistence layer responsible for durable engagement state and recovery.
- A reporting subsystem responsible for converting structured assessment state into operator-consumable results.

The framework is designed to keep these responsibilities separate so that autonomous reasoning, tool execution, policy enforcement, and evidence management do not become entangled in one execution path.

## 1. Multi-agent decomposition

An assessment is not a single linear script.

Real testing workflows contain branching decisions, dependencies, repeated validation, incomplete observations, and situations where the next useful action depends on the results of previous actions.

Seth.rs decomposes these responsibilities into specialized execution roles.

### Planner

The planner reads the exploration graph, evaluates the current engagement state, examines coverage and outstanding objectives, and emits new intents when there is an uncovered direction worth pursuing.

It is the sole intent generator.

The planner does not directly execute tools. Its responsibility is to translate objectives and accumulated state into structured work.

### Worker

A worker claims one intent from the frontier queue, resolves its associated assets and prerequisites, executes the intent through registered skills, and writes the resulting observations or findings back into the system.

A worker is constrained to the intent it claimed. It does not independently expand the engagement into unrelated work or create arbitrary execution objectives.

After completing its intent, the worker returns control to the orchestration loop.

### Retester

The retester performs controlled re-evaluation of existing findings.

It can re-run a finding under specified conditions, including an optional fixed-version or remediation context, and record the result as:

- `still_reproducible`
- `fixed`
- `cannot_confirm`

Retesting is a separate operation from initial discovery. It preserves the original finding and evidence history rather than overwriting the assessment record with a new result.

### Graph correlator

The graph correlator extracts typed entities and relationships from structured findings, constructs an attack-path graph, identifies candidate paths, scores their relevance, and surfaces potential chokepoints.

It operates on accumulated assessment data rather than treating every finding as an isolated result.

The correlator is intended to support contextual analysis such as how an exposed service, a compromised identity, and an access-control weakness may relate to a broader attack path.

This decomposition allows the framework to evolve toward autonomous assessment without collapsing planning, execution, verification, and correlation into a single uncontrolled agent loop.

## 2. Policy-first operation

Offensive-security automation requires explicit boundaries between what an agent proposes and what the system permits.

Every agent and skill invocation passes through a centralized policy layer that evaluates:

- Whether the agent is permitted to run.
- Whether the requested action is prohibited.
- Whether the target belongs to the authorized engagement scope.
- Whether the action requires operator approval.
- Whether the execution context contains enough information to make a safe policy decision.

High-risk skills declare their risk level and approval requirements.

The policy engine enforces these declarations centrally rather than relying on individual skills to remember to request authorization.

The intended execution boundary is:

```text
Agent
  |
  v
Agent::run_skill
  |
  v
Policy evaluation
  |
  +---- Denied ------> Audit + rejection
  |
  +---- Approval ---> Operator / configured decision
  |
  +---- Allowed ----> Skill execution
                         |
                         v
                     Tool adapter
```

A skill is a capability, not an authority.

It may define how an action is performed, but it does not independently decide whether the engagement is allowed to perform that action.

## 3. CLI-native control plane

The CLI remains the primary operator interface.

It provides a direct, scriptable entrypoint for configuration validation, engagement execution, and workspace inspection.

A CLI-first control plane supports:

- Shell integration.
- Reproducible operator workflows.
- Automation through existing infrastructure.
- Explicit configuration and execution boundaries.
- Easier operational debugging.
- Reduced dependency on a browser-based interface.

An optional embedded static UI can provide a live dashboard without changing the CLI's role as the main entrypoint.

The UI is a presentation and interaction layer, not a replacement for the execution engine or policy subsystem.

## 4. Structured state and auditability

Security tooling is only useful when it can explain what happened, why it happened, and what evidence supports its conclusions.

Seth.rs maintains structured engagement state covering:

- Companies and scoped assets.
- Tasks and objectives.
- Planner-generated intents.
- Worker observations and facts.
- Findings and verification status.
- Graph relationships and asset anchors.
- Execution traces and task metadata.
- Approval challenges and decisions.
- Captured traffic and evidence references.
- Reports and exported graph representations.

The system is designed to preserve a distinction between raw observations, interpreted facts, and verified findings.

An observation does not automatically become a vulnerability merely because a tool or model produced it.

## 5. Extensibility by design

The framework is modular so that new capabilities can be introduced without rewriting the orchestration core.

The intended extension points include:

- Additional agent roles.
- Skill registries and agent-specific capability sets.
- External tool adapters.
- Additional LLM providers.
- Graph entity extractors.
- Graph scoring and path-finding strategies.
- Alternative reporting backends.
- Additional persistence implementations.
- Plugin-based modules.
- Optional REST and daemon control planes.

The core should remain responsible for execution coordination, state integrity, and policy enforcement regardless of how many capabilities are added around it.

---

# System Architecture

Seth.rs is organized as a layered system with explicit responsibility boundaries.

| Layer | Responsibility |
|---|---|
| CLI | Operator-facing commands, configuration validation, engagement entrypoint |
| Orchestration | Agent lifecycle, scheduling, task coordination, persistence, error containment |
| Engine | Planner/worker loop, intent queue, graph-change handling, execution lifecycle |
| Agents | Specialized planner, worker, retester, and correlator logic |
| Skills | Units of capability; declare risk and approval requirements |
| Policy | Agent allowlists, forbidden actions, scope evaluation, approval gating |
| Graph | Entity extraction, relationship construction, attack-path analysis, scoring, export |
| State | Engagement metadata, targets, findings, observations, notes |
| Storage | Database connectivity, repositories, schema migrations |
| Tools | External utility execution and output normalization |
| Proxy | Recording, evidence capture, request replay, traffic inspection |
| LLM | Provider abstraction, routing, budgets, token usage, turn accounting |
| Reporting | JSON, Markdown, and HTML assessment outputs |
| UI | Optional presentation layer for live engagement state |

## Architecture in one line

```text
goal
  -> intent
  -> policy
  -> skill
  -> tool
  -> observation
  -> evidence
  -> finding
  -> graph mutation
  -> planner
```

The graph is the shared knowledge substrate.

The event loop is the execution substrate.

The policy layer is the authorization substrate.

The evidence model is the verification substrate.

The database is the persistence substrate.

## Architectural boundaries

The system is intended to enforce several dependency boundaries:

- The core domain model does not perform database I/O.
- The storage crate owns database communication and repository operations.
- The engine owns scheduling and execution coordination.
- Agents express assessment logic but do not bypass policy.
- Skills represent capabilities and do not independently authorize themselves.
- Tool adapters own external process execution and output normalization.
- The LLM subsystem owns provider communication and usage accounting.
- The graph subsystem owns typed entity extraction and relationship analysis.
- Reporting consumes structured state instead of directly interpreting arbitrary tool output.

These boundaries reduce the number of components that need to be trusted to perform any particular operation.

---

# State Model: The Dual Graphs

Seth.rs separates the representation of the environment from the representation of assessment progress.

The two graphs serve different purposes and are linked through explicit anchors.

## Asset graph

The asset graph represents the environment under assessment.

It is shared across tasks and engagements associated with the same company.

It models entities such as:

```text
root_domain
    |
    v
subdomain
    |
    v
ip
    |
    v
service
    |
    v
app
    |
    v
endpoint
```

The hierarchy is a conceptual containment model. Actual discovered relationships may be richer than a simple tree, and graph correlation can introduce relationships that do not correspond to direct containment.

### Asset ownership

Assets belong to companies.

A hostname discovered under two different companies is represented as two company-scoped assets rather than being globally merged into one record.

This prevents accidental cross-engagement attribution and preserves the ownership context of an observation.

### Deduplication

Asset deduplication is program-controlled.

The uniqueness constraint is:

```text
(company_id, dedup_key)
```

The program computes the deduplication key from the asset kind and normalized value.

Agents submit raw observations rather than deciding the canonical identity of an asset.

This keeps asset identity deterministic and reduces the risk of duplicate entities caused by inconsistent agent formatting.

### Containment

Each asset contains a `parent_id` relationship that supports containment and traversal.

The asset graph can be used to answer questions such as:

- Which services belong to a discovered host?
- Which endpoints were observed under a particular application?
- Which assets were associated with a given company?
- Which discovered entities have not yet been tested?
- Which testing intents touched a particular asset?

## Exploration graph

The exploration graph represents the progress and reasoning history of an individual task.

It is not a duplicate of the asset graph.

It records the relationship between objectives, dispatched work, observations, and findings.

### Node kinds

| Node | Meaning |
|---|---|
| `goal` | Top-level task objective |
| `intent` | A direction dispatched by the planner |
| `fact` | A structured observation produced by execution |
| `finding` | A vulnerability or issue associated with evidence |
| `hint` | A reusable pointer to a prior observation or useful context |

### Edge kinds

| Edge | Meaning |
|---|---|
| `spawns` | A goal creates an intent |
| `derived_from` | An intent originates from an existing fact |
| `yields` | An intent produces a fact or finding |
| `proves` | An intent establishes evidence supporting a finding |

An exploration graph preserves the lineage of a task.

A finding is not merely a record with a title and severity. It is associated with the direction that produced it, the observations that informed it, and the evidence that supports its verification status.

## Anchors connect the graphs

The `exploration_anchors` relationship connects exploration nodes to concrete assets.

```text
Exploration graph                 Asset graph

goal
 |
 +-- spawns --> intent -------- anchor --------> subdomain
                   |
                   +-- yields --> fact --------> service
                   |
                   +-- proves --> finding -----> endpoint
```

Anchors support:

- Asset-level test coverage.
- Intent-to-asset attribution.
- Finding-to-asset attribution.
- Exploration history associated with a particular asset.
- Coverage analysis across multiple tasks.
- Graph traversal between testing progress and discovered infrastructure.

The planner reads the exploration graph and uses its anchors to understand which assets have already been examined and which testing directions remain uncovered.

A worker writes new exploration nodes and asset observations back into the system, establishing new anchors as appropriate.

This creates a feedback loop between environmental discovery and assessment progress.

---

# Graph Semantics and Invariants

The dual-graph model is designed to preserve several important distinctions.

## Environment versus exploration

The asset graph describes what exists or has been observed to exist.

The exploration graph describes what the framework attempted, what it learned, and how those observations relate to the assessment objective.

A service discovered during one task may be relevant to another task without requiring the second task to inherit the first task's entire reasoning history.

The asset can be reused.

The exploration context remains task-specific.

## Observation versus interpretation

Raw tool output is not automatically a canonical fact.

The system should distinguish:

```text
Tool output
    |
    v
Normalized observation
    |
    v
Structured fact
    |
    v
Potential finding
    |
    v
Evidence-backed verification
```

Each stage adds structure or interpretation.

This distinction makes it possible to retain uncertain or incomplete observations without treating them as verified vulnerabilities.

## Graph mutation as an execution event

Graph changes are not merely storage updates.

They represent changes in the system's understanding of the engagement.

A new fact may reveal an untested asset.

A new asset may create additional testing directions.

A finding may establish a prerequisite for another intent.

A retest may alter the current verification status of a finding.

These changes can trigger planner reevaluation.

## Coverage and lineage

The exploration graph is intended to preserve enough lineage to determine:

- Which goal produced an intent.
- Which intent produced an observation.
- Which facts informed a later direction.
- Which findings were produced by a specific testing action.
- Which assets were touched by an intent.
- Which directions remain unexplored.
- Which testing actions have already been attempted.

This allows planning to operate on explicit engagement state rather than relying exclusively on conversational context or an agent's temporary memory.

---

# Execution Model

Seth.rs uses an event-driven planner/worker loop.

The planner does not continuously issue work simply because it is active.

Instead, graph mutations and relevant execution events wake the planner so it can reevaluate the current state.

```text
                 Graph mutation
                       |
                       v
              Graph-change event
                       |
                       v
               Debounce window
                       |
                       v
                  Planner
                       |
                       v
          Read graph / coverage / scope
                       |
                       v
          Determine uncovered directions
                       |
                       v
          Dispatch 0..N structured intents
                       |
                       v
              Frontier intent queue
                       |
                       v
                  Worker pool
                       |
                       v
                Claim one intent
                       |
                       v
             Resolve prerequisites
                       |
                       v
              Policy-gated skills
                       |
                       v
               External tooling
                       |
                       v
          Normalize output / capture data
                       |
                       v
             Write assets / facts
                       |
                       v
              Write findings
                       |
                       v
             Update graph + anchors
                       |
                       v
              Wake planner again
```

A planner wake-up does not necessarily produce new work.

Most wake-ups should result in zero new intents when no useful direction remains uncovered.

This is an intentional property of the execution model: the planner is responsible for determining whether additional work is justified, not for maintaining an artificial stream of activity.

## Intent lifecycle

An intent is a structured unit of work.

Its lifecycle is conceptually:

```text
created
   |
   v
queued
   |
   v
claimed
   |
   v
executing
   |
   +----> completed
   |
   +----> failed
   |
   +----> cancelled
   |
   +----> blocked by policy
```

The intent queue provides claim semantics so that multiple workers do not independently execute the same queued item under ordinary scheduling conditions.

An intent carries the information needed to constrain execution, including its objective and associated asset identifiers.

Workers fetch the raw assets associated with the intent rather than relying exclusively on potentially stale model-generated descriptions.

## Durable attack chains

Assessment workflows frequently involve ordered dependencies.

For example:

```text
discover exposed service
        |
        v
identify authentication weakness
        |
        v
establish credential exposure
        |
        v
evaluate authorized access impact
```

The planner retains a task-level todo list across wake-ups.

It records the intended chain and dispatches subsequent steps when their prerequisites are satisfied by accumulated facts.

This avoids treating each planner invocation as a completely independent reasoning session.

A prerequisite that has not been established remains unresolved.

A dependent action should not be dispatched merely because the planner predicts that its prerequisite is likely to exist.

## Shared worker traces

Workers can search execution traces produced by other workers.

The intended trace interfaces include:

```text
search_all_worker_traces
list_worker_traces
get_worker_trace
```

Traces preserve useful execution context that may not have become a formal graph fact.

Examples include:

- Relevant response snippets.
- Unexpected errors.
- Hidden or discovered parameters.
- Redirect behavior.
- Tool output that may require follow-up.
- Partial observations that did not independently establish a finding.

Trace reuse allows subsequent workers to benefit from prior execution without requiring every observation to be promoted into the formal knowledge graph.

Workers remain confined to the intent they claimed.

---

# Planner and Worker Responsibilities

## Planner responsibilities

The planner is responsible for:

- Reading current engagement state.
- Evaluating the task objective.
- Examining facts and findings.
- Determining which directions remain uncovered.
- Identifying prerequisites for dependent work.
- Producing structured intents.
- Avoiding redundant or already-completed directions.
- Evaluating whether the goal is proven, unresolved, or exhausted.
- Respecting task and intent budgets.
- Entering forced wrap-up when execution resources are exhausted.

The planner is not responsible for directly launching external utilities.

It emits work into the orchestration system.

## Worker responsibilities

The worker is responsible for:

- Claiming one intent.
- Resolving associated assets and relevant prior observations.
- Selecting appropriate registered skills.
- Invoking the policy-gated skill execution path.
- Running authorized tooling.
- Normalizing tool output.
- Producing structured facts and findings.
- Binding evidence where applicable.
- Updating the exploration and asset graphs.
- Recording execution traces.
- Returning control to the scheduler.

A worker is not a second planner.

Its scope is the execution of a claimed direction.

## Concurrency model

The intended execution model uses Tokio structured concurrency.

- One planner loop per engagement.
- N worker tasks per engagement.
- Tokio `JoinSet` for worker lifecycle management.
- `tokio::sync::broadcast` for graph-change events.
- Debouncing to avoid unnecessary planner wake-ups during bursts of graph mutations.
- An `mpsc` frontier queue for intent dispatch and claiming.

The engine is responsible for lifecycle coordination rather than directly executing security tools.

### Cancellation and shutdown

A cancelled engagement stops dispatching new work.

In-flight workers are allowed to finish their current tool call where appropriate, then persist their state and terminate.

The system should preserve execution state during shutdown rather than abandoning partially completed work without a record.

Structured concurrency provides a clear boundary for:

- Worker cancellation.
- Engagement shutdown.
- Task draining.
- Error propagation.
- Final state persistence.

### Data-race freedom

Rust's ownership and synchronization model provides compile-time protection against many classes of data races.

Shared graph state is intended to use synchronization primitives such as `Arc<RwLock<...>>` or repository-backed state through sqlx.

This does not eliminate logical races, duplicate work, transaction conflicts, or incorrect state transitions.

Those remain application-level concerns requiring explicit queue semantics, graph invariants, and persistence coordination.

---

# Policy Control Plane

The policy engine is the security-critical core.

It is the layer that must never be bypassed.

The intended enforcement point is `seth_core::policy`, invoked centrally by the agent's skill execution path.

## Policy evaluation

Every skill invocation passes through the following evaluation stages:

1. **Agent allowlist** — Is the requesting agent allowed to execute?
2. **Forbidden actions** — Does the requested action match a prohibited agent-level or skill-level action?
3. **Scope evaluation** — Is the requested target within the authorized engagement scope?
4. **Risk evaluation** — Does the skill declare a high-risk execution class?
5. **Approval evaluation** — Does the action require explicit operator approval?
6. **Execution decision** — Is the action permitted to proceed under the evaluated policy?

A rejection should be recorded as a policy outcome rather than silently discarded.

## Central enforcement

The skill execution path is intended to be:

```text
Agent
  |
  v
run_skill(...)
  |
  v
Policy evaluator
  |
  +---- Forbidden
  |
  +---- Out of scope
  |
  +---- Approval required
  |
  +---- Allowed
           |
           v
      Skill::execute
           |
           v
      Tool execution
```

The skill does not independently decide whether it may run.

This prevents a newly added skill from accidentally omitting authorization checks because its author forgot to call the policy engine.

## Forbidden actions

Forbidden actions can be defined at the engagement or skill level.

The policy engine evaluates action names against configured restrictions.

An action that is prohibited should not become executable simply because it was requested by a different agent or routed through a different skill.

## Risk declarations

Skills declare their risk level and approval requirements.

A skill requiring approval remains subject to central approval enforcement even if the agent attempts to invoke it through an alternate execution path.

The intended model is capability-oriented:

- Skills describe what they can do.
- Agents describe when and why to use them.
- Policy decides whether they may execute.
- The engine manages execution lifecycle.
- The evidence system records the resulting observations.

---

# Scope Evaluation

Scope matching is intended to be deterministic and fail-closed.

## Allowed targets

The policy engine supports:

- Explicit hosts.
- IP addresses.
- CIDR ranges.
- Hostnames.
- Exact domain names.
- Wildcard domains.

## Blocked targets

Blocked targets can include:

- Explicit hosts.
- IP addresses.
- CIDR ranges.
- Hostnames.
- Wildcard domains.
- Specific hosts excluded from a broader permitted CIDR.

Blocked rules take precedence over broader allowed rules.

For example:

```yaml
allowed_targets:
  - "192.168.1.0/24"

blocked_targets:
  - "192.168.1.50"
```

The broader network is permitted, but the explicitly blocked address remains denied.

## CIDR matching

A permitted CIDR is evaluated against the target's parsed network address.

A target inside an allowed range may be permitted unless a more specific blocked rule applies.

Malformed addresses and ambiguous network definitions are not treated as valid scope declarations.

## Hostname matching

Hostname rules support exact matching and suffix matching.

The implementation must distinguish the intended hostname boundary from a simple string suffix.

For example, an exact rule for:

```text
example.com
```

should not implicitly authorize:

```text
notexample.com
```

## Wildcard domains

A rule such as:

```text
*.example.com
```

matches subdomains of `example.com`.

It does not automatically match the apex domain:

```text
example.com
```

The apex must be separately permitted if it is part of the intended scope.

## Fail-closed behavior

The policy engine denies execution when:

- The target cannot be parsed.
- Scope definitions are missing.
- A rule is ambiguous.
- A required policy decision cannot be established.
- A target cannot be reliably associated with the engagement scope.

Fail-closed behavior is a deliberate safety property.

An uncertain authorization decision should not become an implicit allow.

---

# Approval and Command Gating

High-risk actions can require explicit operator approval.

The approval system is centrally enforced and records both the decision and the identity of the deciding authority.

## Approval rule types

Approval rules may match by:

- Exact action name.
- Regex over the action or command.
- Bash argv prefix represented as a JSON array of one to eight tokens.

Example:

```json
["git", "push"]
```

The argv-prefix matcher is intentionally restrictive.

It matches a single simple command whose parsed argument prefix equals the rule exactly.

## Simple-command semantics

The following constructs do not match an argv-prefix rule:

- Pipes.
- Command lists.
- Redirections.
- Prefix environment assignments.
- Subshells.
- Background jobs.
- Wrapper programs.
- Command substitutions.
- Parameter substitutions.

The matcher does not treat shell text as an arbitrary substring.

For example:

```json
["git", "push"]
```

can match:

```bash
git push --force
```

But it does not match:

```bash
git -C /repo push
```

The command's initial argument sequence differs from the configured prefix.

Flags and additional arguments are ignored only after the required prefix has been established.

## Approval decisions

Each approval records the deciding authority.

| Decider | Meaning |
|---|---|
| `human` | An operator approved the action interactively |
| `rule` | A configured standing rule matched |
| `model` | An LLM-driven approval decision under explicitly configured constraints |
| `system` | A system policy decision, such as a fail-closed timeout |

A model-generated decision is not authoritative over the underlying scope and forbidden-action policy.

Approval does not override a prohibited action or an out-of-scope target.

## Audit trail

Approval challenges and outcomes are written to an append-only, fsync'd JSONL audit log.

The approval log is separate from ordinary operational logs.

It is intended to preserve a durable record of:

- The requested action.
- The policy context.
- The approval challenge.
- The decision.
- The deciding authority.
- The resulting execution outcome.

The audit trail provides traceability for policy decisions but should not be treated as tamper-proof against a fully compromised host.

## Target gate

An optional target gate can refuse destinations that were not explicitly approved.

It is disabled by default and intended as an additional control for API-driven engagements.

The target gate is independent of scope rules.

This allows an operator to maintain a broad authorized scope while requiring tighter per-destination confirmation before execution.

---

# Budgets and Resource Governance

Autonomous execution requires explicit limits on reasoning, scheduling, and tool usage.

Seth.rs uses task-level and intent-level budgets.

## Task budget

The task budget applies to the entire engagement task, including planner and worker activity.

```text
SETH_TASK_BUDGET_TOKENS
SETH_TASK_BUDGET_TURNS
```

It caps total task token usage and model turns.

## Intent budget

The intent budget applies to an individual worker execution.

```text
SETH_INTENT_BUDGET_TOKENS
SETH_INTENT_BUDGET_TURNS
```

It prevents one intent from consuming an unreasonable portion of the engagement's execution resources.

## Forced wrap-up

When a task approaches its configured budget, it enters a forced wrap-up state.

During wrap-up:

- The planner produces a summary of current assessment state.
- The planner records its final goal judgment.
- New exploratory work is restricted.
- Workers may only perform permitted write-back operations.
- The system preserves the accumulated engagement state.

The framework should not start a new worker when the remaining budget cannot reasonably cover the estimated execution cost.

## Worker cost estimation

The per-worker cost estimate begins from configured defaults until workers finish and provide actual usage information.

The intended defaults are:

```text
50,000 tokens
10 turns
```

The estimate is updated from observed worker execution cost during the current process.

A restarted task restores previously recorded usage from the usage ledger.

A task already in wrap-up should resume with only its remaining wrap-up reserve rather than starting another exploratory cycle.

## Budget accounting

The LLM subsystem is responsible for:

- Provider usage tracking.
- Token accounting.
- Turn accounting.
- Intent-level budget enforcement.
- Task-level budget enforcement.
- Usage ledger persistence.
- Provider rotation where configured.
- Wrap-up state coordination.

Budget accounting should remain independent of the planner's reasoning about whether a task is complete.

The planner may decide that more work is useful.

The budget subsystem decides whether the system can afford to perform it.

---

# Noise Governance

Seth.rs includes a per-host noise governor intended to regulate the request rate generated by proxy-aware execution paths.

The governor provides pacing, jitter, backoff, and request deduplication.

## Profiles

```text
SETH_NOISE_PROFILE=quiet|balanced|aggressive|off
```

| Profile | Per-host rate | Burst | In-flight |
|---|---:|---:|---:|
| Quiet | 2 req/s | 4 | 1 |
| Balanced | 5 req/s | 10 | 2 |
| Aggressive | 20 req/s | 40 | 4 |

These values represent configured pacing behavior rather than a guarantee about total traffic generated by every integrated utility.

## Request pacing

The governor is intended to provide:

- Per-host rate limits.
- Burst control.
- Concurrent request limits.
- Jitter.
- Retry handling.
- Backoff on HTTP 429 and 503.
- Bounded retries.
- Respect for `Retry-After` where applicable.
- Identical in-flight GET deduplication.
- Brief caching of eligible requests.

The intended retry behavior is restricted to safe request classes such as:

```text
GET
HEAD
OPTIONS
```

The governor should not automatically replay arbitrary mutating requests.

## Request caching

Eligible requests are briefly cached according to the configured profile.

```text
Quiet       60 seconds
Balanced    30 seconds
Aggressive  10 seconds
```

Mutating methods such as POST, PUT, PATCH, and DELETE are not cached.

## Scanner guidance

When a noise profile is configured, agents receive a code-owned prompt block containing the profile's per-host limits and relevant rate or delay flags for installed scanners.

The guidance instructs agents to:

- Test one host at a time where applicable.
- Respect the configured rate.
- Back off on 429 and 503 responses.
- Avoid increasing request rates to meet an arbitrary deadline.
- Preserve the engagement's configured pacing policy.

## Operational limitation

The noise governor is best-effort pacing, not a universal security boundary.

Raw scanners such as nmap may bypass the HTTP recording proxy and its pacing behavior.

A command that performs its own network operations outside the governor is not automatically constrained by proxy-level request controls.

Operators must account for the behavior of each integrated tool independently.

---

# Untrusted-Output Boundary

External tool output, web content, and discovered system data are untrusted inputs.

A tool result may contain text that attempts to influence the agent's subsequent behavior.

Seth.rs frames tool results for the worker, planner, and chat agents between nonce-tagged markers so that the model receives a clear distinction between system instructions and external data.

The intended boundary is:

```text
Trusted instructions
        |
        v
Agent reasoning
        |
        v
Tool execution
        |
        v
External result
        |
        v
Nonce-tagged data framing
        |
        v
Agent consumes result as untrusted data
```

The boundary is enabled by default.

It can be disabled with:

```text
SETH_UNTRUSTED_BOUNDARY=0
```

## Security intent

The framing mechanism is intended to reduce the risk that instructions embedded in tool output are treated as authoritative system instructions.

It does not make the model immune to prompt injection.

It is a defense-in-depth measure and should be combined with:

- Central policy enforcement.
- Explicit scope validation.
- Restricted tool capabilities.
- Structured execution requests.
- Evidence validation.
- Operator approval where required.

The framing overhead is approximately 154 bytes per tool result plus a system note.

---

# Evidence and Verification Model

Seth.rs is designed to distinguish an observed issue from a verified finding.

A finding should be supported by evidence that can be inspected and, where possible, reproduced.

## Finding attributes

Findings carry:

- A proof-of-exploit strength level (`POE`).
- A verification status.
- A descriptive note.
- Optional evidence quotes.
- References to captured request/response exchanges.
- Asset and exploration graph associations.

The intended verification states include:

```text
unverified
verified
fixed
cannot_confirm
```

## Evidence binding

A finding may bind to captured request/response evidence.

The evidence binding associates a claim with the underlying exchange that supports it.

A finding is considered verified only when its bound proof or response and its verbatim evidence quotes support the claim.

The verification process is intended to ensure that the reported issue is not based solely on:

- An LLM-generated conclusion.
- A scanner's severity label.
- An unexplained tool output.
- An inferred vulnerability without supporting observations.

## Evidence quote validation

Evidence quotes are checked against the captured response material.

Gzip and deflate response bodies are decoded before quote validation.

This allows evidence validation to operate against the decoded response content rather than requiring the quote to match the compressed representation.

## Verification status and proof strength

Verification status and proof strength are distinct concepts.

A finding may have a high impact but weak evidence.

A finding may have strong evidence but limited severity.

The reporting layer should preserve both dimensions rather than collapsing them into a single confidence or severity label.

## Finding history

Retesting should not erase original evidence.

A remediation test records the latest verification result while preserving the original discovery context and report history.

The framework is intended to support findings that can be:

- Reproduced.
- Re-evaluated.
- Marked fixed.
- Reopened when later testing demonstrates continued reproducibility.
- Preserved for comparison across assessment iterations.

---

# Recording Proxy and Traffic Replay

Seth.rs includes a recording MITM proxy intended to capture request/response exchanges generated by proxy-aware Bash and HTTP tool execution.

The default recording proxy endpoint is:

```text
127.0.0.1:8788
```

## Proxy responsibilities

The proxy is intended to:

- Generate a local certificate authority on first startup.
- Record request/response exchanges.
- Trace tool calls that use the configured proxy.
- Store traffic evidence for later inspection.
- Bind traffic evidence to findings.
- Support controlled request replay.
- Preserve certificate verification using the recording CA's SPKI pin.

The system does not intentionally disable certificate verification as a general mechanism.

## Traffic capture

Captured exchanges may include:

- Request method.
- Request URL.
- Headers.
- Request body.
- Response status.
- Response headers.
- Response body.
- Timing and associated tool execution metadata.

Traffic records provide a basis for evidence inspection and replay.

## Replay

The traffic detail view can replay a captured request using its recorded method, URL, headers, and stored body.

Replay is disabled while only a body preview is loaded.

This prevents the UI from presenting a partially reconstructed exchange as a fully replayable request.

## Evidence association

Captured exchanges can be associated with findings.

This association allows the reporting subsystem to show which recorded interaction supports a specific vulnerability claim.

The graph can also anchor the finding to the relevant asset and preserve its exploration lineage.

## Storage considerations

Traffic capture can generate significant storage volume.

The `data/` directory is intended to contain:

- Spilled HTTP/TCP traffic blobs.
- LLM transcripts.
- Task working files.
- Local task archives.
- Other execution artifacts.

Heavy engagements can fill the host disk if the working directory is placed on a small volume.

Operators should allocate sufficient storage and implement appropriate retention and backup policies.

---

# Persistence and Deployment

PostgreSQL is the primary persistence backend.

The storage subsystem is intended to preserve engagement state independently of agent memory or process lifetime.

## PostgreSQL

The schema is organized into two principal graph domains.

### Asset graph tables

- Companies.
- Assets.
- Asset ownership.
- Parent-child relationships.
- Asset deduplication state.

### Exploration graph tables

- Tasks.
- Exploration nodes.
- Exploration edges.
- Exploration anchors.
- Task metadata and associated state.

## Migration model

Migrations are applied at startup.

The intended migration sequence is:

1. Apply the embedded schema baseline.
2. Discover pending numbered migrations.
3. Apply migrations in order.
4. Execute each migration within its own transaction.
5. Start normal operation after schema initialization completes.

Restarting the new binary is the intended upgrade mechanism.

Database migration failures should prevent the system from starting against an incompatible schema rather than allowing partial initialization to proceed silently.

## Database configuration

The database can be configured using:

```text
SETH_PG_DSN
```

or individual connection variables.

The individual variables are recommended when the database password contains URL-special characters.

```text
SETH_PG_HOST
SETH_PG_PORT
SETH_PG_USER
SETH_PG_PASSWORD
SETH_PG_DBNAME
SETH_PG_SSLMODE
```

The default port is:

```text
5432
```

Supported SSL modes include:

```text
disable
require
verify-ca
verify-full
```

When individual variables are used, the program percent-encodes the username and password as required for the database connection string and removes `SETH_PG_PASSWORD` from the environment at startup.

## SQLite

An optional SQLite backend is intended for simple engagements.

It provides:

- Portable local state.
- Easy inspection.
- Durable engagement persistence.
- Reduced setup requirements.

The backend is selected through runtime configuration.

PostgreSQL remains the primary backend for multi-agent and long-running engagements.

## Single-binary deployment

The release artifact is intended to be a single executable binary.

The optional UI can be embedded at build time through:

```text
--features embed-ui
```

The embedded interface uses `rust-embed`.

PostgreSQL remains the principal external dependency.

Release packaging is intended to include:

- Release archives.
- SHA-256 checksums.
- CycloneDX SBOM.
- Build provenance attestations.

These are release engineering goals and should only be represented as available release features when their implementation and publication are complete.

## External PostgreSQL

To use an external PostgreSQL instance, configure the appropriate `SETH_PG_*` variables and restart the application.

Database configuration is startup configuration.

There is no intended runtime database switcher that changes the engagement's active source of truth during execution.

## Reverse proxy deployment

The API and SSE stream share the default port:

```text
127.0.0.1:8787
```

When exposing the application through a reverse proxy:

- Keep the internal application port private.
- Disable response buffering for SSE.
- Disable proxy caching for streaming endpoints.
- Configure sufficiently long read timeouts.
- Redirect plain HTTP to HTTPS.
- Configure `SETH_TRUSTED_PROXIES` with the CIDRs of proxies that are actually trusted.

The trusted proxy configuration allows correct client attribution for login rate limiting and HTTPS-aware security behavior.

Trust only proxies under operator control.

A trusted proxy can potentially claim arbitrary client addresses, so incorrect proxy configuration can undermine client attribution.

## Backups and secret recovery

The database and the `keys/` directory must be backed up together.

Stored secrets are encrypted using the configured secret key.

The encryption key is stored at:

```text
keys/secret.key
```

It is generated at first startup and protected with restrictive file permissions.

The key is associated with other application keys such as:

```text
keys/jwt.key
```

Encrypted application data may include:

- LLM API keys.
- Proxy credentials.
- Gateway custom headers.
- MCP environment variables.
- Task credentials.
- Notification configuration.
- Search keys.
- Custom-tool execution specifications.
- Capture-proxy rewrite rules.
- Traffic snapshots.

A database backup without the corresponding encryption key cannot restore those secrets.

---

# Configuration

Seth.rs uses a YAML engagement file alongside environment variables for database connectivity and runtime configuration.

A typical engagement defines:

- Engagement metadata.
- Scope boundaries.
- Runtime settings.
- Workspace configuration.
- Noise profile.
- Budget constraints.
- Approval behavior.
- Agent allowlists.
- Forbidden actions.
- High-risk actions.
- Plugin definitions.
- Domain-specific configuration for AD and cloud workflows.

## Example engagement configuration

```yaml
engagement: "seth-assessment"

scope:
  allowed_targets:
    - "127.0.0.1"
    - "localhost"
    - "http://localhost"

  blocked_targets:
    - "192.168.0.0/16"

  allowed_agents:
    - "planner"
    - "worker"
    - "retester"
    - "correlator"

  forbidden_actions:
    - "exploit"
    - "dir_bruteforce"

  high_risk_actions:
    # Agent-level actions requiring operator approval.
    # Skill-level actions are gated by each skill's requires_approval flag.
    - "scan_target"
    - "web_probe"
    - "download_file"
    - "ad_domain_review"
    - "cloud_provider_review"
    - "build_attack_graph"

runtime:
  workspace: "workspace"
  log_dir: "logs"
  verbose: true
  state_backend: "postgres"
  sqlite_path: "workspace/seth.db"

noise:
  profile: "balanced"

budgets:
  task_tokens: 2000000
  task_turns: 200
  intent_tokens: 100000
  intent_turns: 20

approvals:
  mode: "interactive"
  operator_name: null
  prompt_timeout_seconds: null

plugins: []
```

## Environment variables

| Variable | Purpose |
|---|---|
| `SETH_PG_*` | PostgreSQL connection configuration |
| `SETH_PG_DSN` | Full PostgreSQL connection string |
| `SETH_LLM_PROVIDER` | Provider selection: anthropic, openai, openai-compatible, ollama |
| `SETH_LLM_MODEL` | Model identifier |
| `SETH_LLM_BASE_URL` | Provider endpoint |
| `SETH_LLM_API_KEY` | Provider credential |
| `SETH_TASK_BUDGET_TOKENS` | Task-level token budget |
| `SETH_TASK_BUDGET_TURNS` | Task-level turn budget |
| `SETH_INTENT_BUDGET_TOKENS` | Worker intent token budget |
| `SETH_INTENT_BUDGET_TURNS` | Worker intent turn budget |
| `SETH_NOISE_PROFILE` | quiet, balanced, aggressive, off |
| `SETH_UNTRUSTED_BOUNDARY` | Set to 0 to disable tool-output framing |
| `SETH_TRUSTED_PROXIES` | CIDRs for trusted reverse proxies |
| `SETH_SECRET_KEY` | 32-byte encryption key, base64 or hex |
| `SETH_BIND_ADDR` | Application bind address |

Configuration validation should occur before external tool execution.

Invalid scope or policy definitions should produce actionable validation errors rather than being silently ignored.

---

# CLI and Workspace

The CLI provides the operator-facing interface for validation, execution, and workspace inspection.

## Commands

```bash
seth validate --config engagement.yml

seth run --config engagement.yml

seth workspace --config engagement.yml

seth workspace --config engagement.yml --subdirectory downloads
```

## Validate

The validation command:

- Parses the engagement configuration.
- Checks required fields.
- Evaluates scope definitions.
- Checks policy configuration.
- Detects invalid or ambiguous target rules.
- Reports configuration errors before tools are invoked.

## Run

The run command:

- Initializes the engagement workspace.
- Initializes logging and persistence.
- Evaluates execution policy.
- Starts the orchestration engine.
- Coordinates planner and worker execution.
- Handles execution failures.
- Persists accumulated state.
- Produces configured reports and exports.

## Workspace

The workspace command inspects the engagement working directory.

It provides access to:

- Downloads.
- Graph exports.
- Reports.
- State.
- Execution artifacts.
- Task-associated files.

The workspace manager creates and maintains dedicated subdirectories for downloads, exports, reports, and state.

---

# Extensibility

Seth.rs is designed around explicit extension points.

New capabilities should integrate with the existing execution and policy model rather than creating parallel, ungoverned execution paths.

## Adding a new agent

Create a module under:

```text
crates/agents/src/
```

Implement the `Agent` trait and register the agent with the orchestrator.

An agent declares its identity and implements `run()`.

Agents may dispatch skills through the shared execution path, but they do not independently bypass policy enforcement.

## Adding a new skill

Create a module under:

```text
crates/skills/src/
```

Implement the `Skill` trait.

A skill declares:

- Its name.
- Risk level.
- Approval requirement.
- Execution behavior.
- Required inputs.
- Structured output.

The skill is registered with the shared `SkillRegistry`.

Scope and approval enforcement occur centrally through the agent's `run_skill` path.

A skill should not call the policy layer independently as a substitute for central enforcement.

## Adding a new graph correlator

If a new skill introduces a finding type the graph engine does not recognize, add an extractor in `seth_core::graph` and map it in the extractor registry.

The graph engine can then use the resulting typed entities for:

- Relationship construction.
- Attack-path building.
- Path-finding.
- Scoring.
- Chokepoint analysis.
- Graph export.

The goal is to make graph correlation extensible without requiring every new finding type to introduce a separate graph implementation.

## Adding a new tool wrapper

Create a module under:

```text
crates/skills/src/
```

Implement the `Tool` trait and its execution method.

Tool wrappers are responsible for:

- Input validation.
- Command construction.
- Process execution.
- Timeout handling.
- Exit status interpretation.
- Output normalization.
- Structured observation generation.
- Error propagation.

External process execution should remain confined to the tool integration layer.

## Plugins

The plugin loader is intended to support dynamically loaded modules without requiring the orchestration core to be rewritten.

Plugins must still operate within the framework's execution, scope, and policy boundaries.

Plugin extensibility should not imply unrestricted access to the engagement's tools or external systems.

---

# Security Properties and Threat Boundaries

Seth.rs is an offensive-security framework.

Its security model is designed to constrain execution, preserve evidence, protect stored secrets, and provide operator visibility into autonomous activity.

## Operational properties

### Secrets at rest

LLM credentials, proxy credentials, gateway headers, MCP environment, task credentials, notification configuration, chat bot tokens, search keys, custom-tool execution specifications, capture-proxy rewrite rules, and traffic evidence snapshots are encrypted at rest.

The intended encryption mechanism is AES-256-GCM.

The key is stored in:

```text
keys/secret.key
```

or supplied through:

```text
SETH_SECRET_KEY
```

The application should refuse to start when encrypted data exists but no usable decryption key is available.

### First-run claim

The `/setup` flow requires a one-time token printed at startup.

The UI binds to localhost by default.

This is intended to reduce the risk of an unauthenticated first-run setup being exposed to a network.

### Login protection

Login attempts are rate-limited to 10 attempts per minute per client IP.

`SETH_TRUSTED_PROXIES` supports correct client attribution when the application is deployed behind a trusted reverse proxy.

### Untrusted tool output

Tool output is framed as data for agent consumption by default.

The prompt-injection boundary is intended to prevent external content from being interpreted as trusted instruction text.

### Fail-closed policy

Unparseable targets, ambiguous scope rules, and missing authorization context result in denial.

### Release integrity

Release archives are intended to include SHA-256 checksums, a CycloneDX SBOM, and build provenance attestations.

These artifacts support integrity checking and supply-chain visibility.

## Operator responsibilities

Operators remain responsible for:

- Obtaining proper authorization.
- Defining assessment scope accurately.
- Respecting legal and contractual boundaries.
- Handling collected information responsibly.
- Protecting credentials, evidence, logs, and reports.
- Reviewing policy configuration.
- Understanding the capabilities of integrated tools.
- Monitoring engagement behavior.
- Ensuring the environment can safely support the selected execution profile.

Policy enforcement, centralized approval, and audit logging support disciplined operation.

They do not replace authorization, operator judgment, or operational oversight.

## Threat boundaries

The framework is not intended to claim immunity against:

- Prompt injection.
- Malicious tool output.
- Compromised external utilities.
- Incorrect operator scope.
- Database compromise.
- Host compromise.
- Unsafe plugin implementations.
- LLM hallucination.
- Logical races or duplicate execution.
- Tool behavior that bypasses the recording proxy.
- Network activity generated outside the noise governor.

The architecture reduces the impact of these risks through separation of responsibilities, policy enforcement, structured state, and evidence-based verification.

---

# Clean-Room Boundary

Seth.rs is a clean-room implementation.

- Architectural inspiration: ARTEX and Pandora.
- No source code from either project was copied, adapted, or translated.
- Design ideas were derived solely from their public READMEs and documentation.
- `DESIGN.md` records the architecture in original wording.
- `NOTICE` documents the clean-room boundary and attribution.

Seth.rs is licensed under Apache-2.0 and is independent of the licenses of the projects from which it draws architectural inspiration.

Architectural inspiration does not imply source-code inheritance, project affiliation, or compatibility guarantees.

---

# Repository Layout

```text
Seth.rs/
├── Cargo.toml                  # Workspace root
├── LICENSE                     # Apache-2.0
├── NOTICE                      # Attribution + clean-room statement
├── DESIGN.md                   # Design record: graphs, policy, budgets
├── README.md
├── rustfmt.toml
├── .github/
│   └── workflows/
│       └── ci.yml
├── crates/
│   ├── core/                   # Domain types, graphs, policy, audit
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── graph.rs
│   │       ├── policy.rs
│   │       ├── approval.rs
│   │       ├── audit.rs
│   │       └── scope.rs
│   │
│   ├── engine/                 # Planner/worker loop and scheduling
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── scheduler.rs
│   │       ├── intent_queue.rs
│   │       └── worker.rs
│   │
│   ├── agents/                 # Planner, worker, retester, correlator
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── planner.rs
│   │       ├── worker.rs
│   │       ├── retester.rs
│   │       └── correlator.rs
│   │
│   ├── skills/                 # Skill registry and tool wrappers
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── registry.rs
│   │       └── nmap.rs
│   │
│   ├── llm/                    # Providers, budgets, usage ledger
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── provider.rs
│   │       ├── rotation.rs
│   │       ├── budget.rs
│   │       └── usage.rs
│   │
│   ├── proxy/                  # Recording proxy, CA, capture, replay
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── ca.rs
│   │       ├── capture.rs
│   │       └── replay.rs
│   │
│   ├── storage/                # sqlx pool, repositories, migrations
│   │   ├── migrations/
│   │   │   └── 0001_dual_graph.sql
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── pool.rs
│   │       └── repos.rs
│   │
│   └── report/                 # JSON, Markdown, HTML renderers
│       └── src/
│           ├── lib.rs
│           ├── json.rs
│           ├── markdown.rs
│           └── html.rs
│
└── cli/
    ├── Cargo.toml
    └── src/
        └── main.rs             # Binary: seth
```

---

# Roadmap

The roadmap reflects the intended development sequence.

## M0 — Workspace Skeleton

**Current milestone**

- Cargo workspace.
- Crate layout.
- CI configuration.
- License.
- NOTICE.
- DESIGN.md.

No functional agents are available at this milestone.

## M1 — Storage and Dual-Graph Schema

- sqlx connection pool.
- Embedded schema baseline.
- Numbered migration support.
- Asset graph repositories.
- Exploration graph repositories.
- CLI task creation.
- Graph dump and inspection.

## M2 — Policy and Approval Control Plane

- Agent allowlist.
- Forbidden-action evaluation.
- Scope evaluation for CIDR, hostname, and wildcard domains.
- Fail-closed policy decisions.
- Central approval enforcement.
- Argv-prefix matching with simple-command-only semantics.
- Append-only, fsync'd audit log.

## M3 — One Agent, One Tool, One Provider

- Planner and worker loop.
- One initial skill: nmap.
- One LLM provider.
- Intent dispatch and claim semantics.
- Structured observations.
- End-to-end closed loop:

```text
goal
  -> intent
  -> skill
  -> tool
  -> fact
  -> graph
  -> planner
```

## M4 — Dual-Graph Correlation

- Typed entity extraction.
- Relationship construction.
- BFS path-finding.
- Multi-factor path scoring.
- Chokepoint analysis.
- Graph export to JSON.
- Graph export to Graphviz DOT.
- Markdown graph representation.

## M5 — Evidence

- Recording MITM proxy.
- Generated local CA.
- Request/response capture.
- Evidence binding to findings.
- Verification status.
- Verbatim evidence quote validation.
- Traffic replay.
- Retest loop.

## M6 — Hardening

- Task token and turn budgets.
- Intent-level budgets.
- Forced wrap-up.
- Noise governor.
- Low-and-slow prompt block.
- Untrusted-output boundary.
- Secrets at rest.
- First-run setup token.
- Login rate limiting.
- Operational hardening.

## M7 — Packaging

- Single-binary deployment.
- Embedded static UI.
- Docker scanner toolchain image.
- Release archives.
- SHA256SUMS.
- SBOM.
- Build provenance.

## Future Enhancements

- REST API control plane.
- Daemon mode.
- Scheduled task execution.
- Secrets analysis agents.
- Log analysis agents.
- Enhanced HTML reporting.
- Embedded attack-path visualization.
- Deeper Active Directory tooling integration.
- NetExec integration.
- PowerView-style collectors.
- Broader AWS, Azure, and GCP CLI collectors.
- Additional graph correlators.
- Expanded tool adapter ecosystem.
- Plugin ecosystem.
- Richer cross-engagement asset correlation.
- More advanced task dependency management.
- Improved resumability and crash recovery.
- Additional provider routing and model-selection strategies.

---

# Development

## Prerequisites

- Rust 1.75+ stable.
- PostgreSQL 16+ for storage development.
- nmap installed locally when using the recon skill.

## Workspace checks

```bash
cargo fmt --all -- --check

cargo clippy --workspace --all-targets -- -D warnings

cargo test --workspace
```

## Run the CLI

```bash
cargo run -p seth-cli -- validate --config engagement.yml
```

## Repository conventions

- `crates/core` contains domain types and policy logic; no I/O.
- `crates/storage` is the only crate that communicates with the database.
- `crates/engine` owns scheduling and execution coordination.
- `crates/engine` does not directly execute external tools.
- `crates/skills` is the only crate responsible for spawning external processes.
- `crates/llm` is the only crate responsible for LLM network calls.
- Policy enforcement lives in `crates/core::policy`.
- Agents invoke policy through the central skill execution path.
- Skills do not independently authorize their own execution.
- Tool wrappers normalize external utility output into structured observations.
- Graph entities and relationships are program-controlled rather than agent-controlled canonical identities.
- Evidence verification is distinct from finding discovery.
- Configuration validation occurs before tool execution.
- Scope and policy failures are treated as denials.

---

# License

Apache License 2.0.

See [LICENSE](LICENSE) and [NOTICE](NOTICE).

Seth.rs is provided for lawful, authorized security testing and research purposes only.

Do not use this project against systems you do not own or do not have explicit permission to assess.

---

# Disclaimer

This project is provided "as is", without any express or implied warranty.

The authors and contributors are not liable for any direct or indirect loss, data loss, system damage, operational disruption, or legal dispute caused by the use of this tool, whether used properly or improperly.

Downloading, installing, or using this project means you have read, understood, and agreed to the applicable terms and responsibilities.
