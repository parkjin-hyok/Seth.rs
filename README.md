# Seth.rs

A clean-room, Rust-native modular multi-agent penetration-testing framework.

Event-driven orchestration over a dual-graph knowledge model — a shared asset graph for what exists, a per-task exploration graph for what was tried and why, linked by anchors. A planner decomposes goals into intents; a worker pool executes them through policy-gated skills backed by real tooling; every write-back mutates both graphs and re-wakes the planner until a goal is proven or a budget is exhausted.

Built for concurrency and auditability: Tokio-structured task scheduling, compile-time data-race freedom, fail-closed approval gating on high-risk actions (including argv-prefix command matching), token/turn budgets with forced wrap-up, a per-host noise governor, and an untrusted-output boundary that frames tool results as data rather than instructions. Findings bind to captured request/response evidence via a recording MITM proxy; traffic is replayable and retestable. State persists in PostgreSQL via sqlx migrations; the control plane is CLI-first with an optional embedded static UI.

Status: M0 — workspace skeleton. No functional agents yet. See Roadmap.

---

Table of contents

· Design philosophy
· Architecture
· State model: the dual graphs
· Execution loop
· Policy control plane
· Budgets and noise governance
· Evidence model
· Persistence and deployment
· Repository layout
· Configuration
· CLI
· Extensibility
· Security properties
· Clean-room boundary
· Roadmap
· Development
· License

---

Design philosophy

Seth.rs is not a chat wrapper around a scanner, and it is not a monolithic exploit suite. It is an orchestration framework: part scheduler, part policy engine, part attack-path correlator, part evidence store, part reporting engine, and part integration layer for external security tooling.

Five principles drive the design.

1. Multi-agent decomposition

An assessment is not a single linear script. Seth.rs decomposes work into specialized roles:

· Planner — reads the exploration graph, judges goals, emits intents only when there is an uncovered direction. Sole intent generator.
· Worker — claims one intent, executes it through skills, writes facts/assets/findings back into both graphs, then stops.
· Retester — re-runs a finding with optional fixed-version/conditions, records still_reproducible / fixed / cannot_confirm.
· Graph correlator — extracts typed entities from findings, builds the attack-path graph, finds and scores paths, surfaces chokepoints.

This decomposition lets the framework evolve toward autonomous assessment without collapsing into spaghetti orchestration logic.

2. Policy-first operation

Real offensive-security workflows must remain controllable, auditable, and scope-aware. Every agent and skill invocation passes through a central policy layer that evaluates:

· whether the agent is allowed to run;
· whether the requested action is forbidden;
· whether the target is inside the authorized scope;
· whether the action requires explicit operator approval before it runs.

High-risk skills declare their own risk level and approval requirement; the policy engine enforces it centrally rather than relying on each skill to remember to ask. Approval challenges and decisions are written to an append-only, fsync'd audit log.

3. CLI-native control plane

The command line remains the most practical interface for operators who want fast iteration, scriptability, transparent execution, easy automation, and direct integration into shell workflows. The CLI supports run, validate, and workspace. An optional embedded static UI provides a live dashboard view without changing how the CLI is invoked.

4. Structured state and auditability

Security tooling is only useful if it can explain what happened, why it happened, and what evidence supports the conclusion. Seth.rs maintains structured engagement state, findings, notes, targets, correlated attack paths, report outputs, audit logs, and execution logs. State persists in PostgreSQL, with an optional SQLite backend for simple engagements.

5. Extensibility by design

The framework is intentionally modular so it can grow into plugin-based agents, a pluggable skill system per agent, external tool adapters, richer task scheduling, graph-based correlation across all collected data, an optional AI-assisted analysis layer, and future REST or daemon modes.

---

Architecture

At a high level, Seth.rs is organized into these layers:

Layer Responsibility
CLI Operator-facing commands; entrypoint for validation, execution, workspace inspection
Orchestration Agent lifecycle, task queue processing, state persistence, plugin loading, error containment
Agent Specialized execution units; planner, worker, retester, correlator
Skill Unit of capability within an agent; declares risk and approval requirement; resolved through a shared registry
Policy Enforces engagement boundaries, gates high-risk actions behind operator approval, blocks out-of-scope activity
Graph Extracts typed entities and relationships from findings, builds the attack-path graph, finds and scores paths, exports
State Tracks targets, findings, notes, metadata
Storage Abstracts persistence: PostgreSQL (primary), SQLite (optional)
Tool Wraps external utilities and normalizes their output
Intelligence Optional, provider-agnostic layer for routing supplied evidence to a local/self-hosted LLM; never authoritative over policy
Reporting Transforms internal state — including correlated attack paths — into operator-consumable outputs

Architecture in one line

```
goal → intent → skill → tool → evidence → finding → graph → planner
```

Two graphs, one audit trail, no chat-wrapper theater.

---

State model: the dual graphs

Seth.rs separates what the goals are from how far testing has progressed into two independent graphs linked by anchors.

Asset graph (shared across tasks)

One source of truth for root_domain / subdomain / ip / service / app / endpoint, owned by companies. Parent-child relationships and deduplication keys are computed by the program; agents only submit raw observations.

```
root_domain → subdomain → ip → service → app → endpoint
```

· Company-scoped: assets belong to a company; the same hostname under two companies is two assets.
· Program-deduplicated: (company_id, dedup_key) is unique; the program computes dedup_key from the asset kind and value.
· Containment: each asset has a parent_id, giving a tree per company.

Exploration graph (per task)

The task's reasoning and progress: goal / intent / fact / finding / hint nodes connected by spawns / derived_from / yields / proves edges into a lineage chain.

Node kind Meaning
goal The task's top-level objective
intent A direction the planner dispatched to a worker
fact An observation a worker wrote back
finding A vulnerability or issue, bound to evidence
hint A reusable pointer to a prior observation

Edge kind Meaning
spawns A goal spawns an intent
derived_from An intent is derived from a fact
yields An intent yields a fact or finding
proves An intent proves a finding

Anchors link them

exploration_anchors(node_id, asset_id) ties intents, facts, and findings to concrete assets: which assets a direction touched, and which intents tested a given asset. This powers asset test coverage and the coverage graph.

```
Exploration graph (per-task)          Asset graph (shared)
  goal ──spawns──▶ intent ──anchor──▶ subdomain
                      │
                      ├──yields──▶ fact ──anchor──▶ service
                      │
                      └──proves──▶ finding ──anchor──▶ endpoint
```

The planner reads the exploration graph, judges goals, and dispatches intents only when there is an uncovered direction. A worker claims one intent, executes it, writes assets/facts/findings back into both graphs, then stops.

---

Execution loop

The engine is event-driven. Any graph change wakes the planner; workers claim and execute intents; write-back triggers the next round, until prove_goal closes the task.

```
graph-change debounce
      │
      ▼
   planner ──▶ read situation (graph overview, coverage, scope)
      │
      ├──▶ dispatch 0..N intents (with asset_ids)
      │         (most wake-ups dispatch 0 — no new direction means done)
      ▼
   frontier intent queue
      │
      ▼
   worker ──▶ claim one intent
      │
      ├──▶ fetch raw assets of the intent's asset_ids
      ├──▶ real tool execution (nmap / bash / http)
      │         │
      │         ▼
      │    recording proxy ──▶ response (fully traced, CA verified)
      │
      ├──▶ write back fact / asset / finding + per-step activity
      │
      └──▶ graph change ──▶ wake planner again (closed loop)
```

Durable attack chains, shared worker memory

Real attack chains are multi-step and ordered: find an injection → get credentials → move laterally. The planner keeps a todolist retained per task across wake-ups: it records the chain once, then dispatches the next step only when its prerequisites are satisfied by facts.

Workers can also search each other's execution traces (search_all_worker_traces, list_worker_traces, get_worker_trace). Observations that never became formal facts — an error message, a response snippet, a hidden parameter — are still reusable by the next worker, while each worker remains confined to the intent it claimed.

Concurrency model

· One planner_loop + N worker tasks per engagement, implemented with Tokio JoinSet.
· Graph-change events broadcast over tokio::sync::broadcast; the planner debounces.
· The frontier intent queue is an mpsc channel with claim semantics.
· Structured concurrency gives clean shutdown and drain: a cancelled engagement stops dispatching, lets in-flight workers finish their current tool call, and persists state.
· Compile-time data-race freedom: shared graph state is Arc<RwLock<…>> or a sqlx repository; no runtime race detector needed.

---

Policy control plane

The policy engine is the security-critical core. It is the one layer that must never be bypassed.

What it evaluates

Every skill invocation passes through seth_core::policy:

1. Agent allowlist — is this agent allowed to run?
2. Forbidden actions — does the requested action match a forbidden pattern (agent-level or skill-level action name)?
3. Scope — is the target inside the authorized scope?
4. Approval — does this action require explicit operator approval before it runs?

Enforcement is central: a skill does not call the policy layer itself. Agent::run_skill does it, so a skill cannot accidentally run ungated.

Scope matching

The policy engine supports:

· Allowed targets — explicit hosts, CIDRs, hostnames, wildcard domains.
· Blocked targets — explicit hosts, CIDRs, hostnames, wildcard domains, including exclusion of blocked hosts from within an otherwise-allowed CIDR range.
· CIDR matching — 192.168.1.0/24 matches any host in that range unless a more specific block applies.
· Hostname matching — exact and suffix matching.
· Wildcard domain matching — *.example.com matches subdomains, not the apex unless also listed.

Matching is fail-closed: an unparseable target, an ambiguous rule, or a missing scope definition is a denial, not an allow.

Approval gating

High-risk skills declare risk and requires_approval. The policy engine enforces both centrally. Approval rules may match by:

· string — exact action name;
· regex — pattern over the action or command;
· argv prefix — a JSON array of 1–8 tokens (Bash only).

An argv-prefix rule matches only a single simple command whose parsed prefix equals the pattern exactly. Pipes, lists, redirections, prefix assignments, subshells, background jobs, wrapper programs, and command/parameter substitutions do not match. Flags are ignored by construction: ["git","push"] covers git push --force, but git -C /repo push matches nothing.

Each approval records who decided:

Decider Meaning
human An operator approved interactively
rule A standing rule matched
model An LLM-driven approval (explicitly scoped, never authoritative over policy)
system A system policy decision (e.g., fail-closed timeout)

Approval challenges and outcomes append to an append-only, fsync'd JSONL audit log. The audit log is separate from operational logs.

Target gate

An optional target gate (off by default, API-only) can refuse destinations that were not explicitly approved, independent of the scope rules. This is defense in depth for engagements where scope is broad but the operator wants tighter per-destination control.

---

Budgets and noise governance

Token and turn budgets

· Task budget (SETH_TASK_BUDGET_TOKENS / SETH_TASK_BUDGET_TURNS) caps a whole task, planner and workers included.
· Intent budget (SETH_INTENT_BUDGET_TOKENS / SETH_INTENT_BUDGET_TURNS) caps one worker run.

Near the limit the task enters a forced wrap-up: the planner writes a summary and final goal judgment, and workers may only write back. A worker is not started when the remaining budget cannot cover its estimated cost. Spend already in the usage ledger is restored after a restart.

The per-worker cost estimate starts from defaults (50,000 tokens and 10 turns) until a worker finishes in the current process. A task already inside the wrap-up reserve only has that reserve left, so a revived run wraps up instead of starting another worker.

Noise governor

SETH_NOISE_PROFILE=quiet|balanced|aggressive paces requests Seth.rs sends to targets:

Profile Per-host rate Burst In-flight
quiet 2 req/s 4 1
balanced 5 req/s 10 2
aggressive 20 req/s 40 4

A profile adds jitter, backs off on 429/503 (honoring Retry-After, bounded retries, GET/HEAD/OPTIONS only), deduplicates identical in-flight GETs, and caches them briefly (60/30/10 s; never POST/PUT/PATCH/DELETE). It logs a per-host noise line each minute.

With a profile set, agents also receive low-and-slow flags for the installed scanners: a code-owned prompt block with the profile's per-host limits and exact rate/delay flags. It tells them to test one host at a time, back off on 429/503, and never raise the rate to meet a deadline.

This is best-effort pacing, not a security boundary. Raw scanners such as nmap are not paced, and neither is a command that bypasses the proxy.

Untrusted-output boundary

Tool results for the worker, planner, and chat agents are framed between nonce-tagged markers so the model treats them as data, not instructions. This is the prompt-injection boundary and is on by default. Disable with SETH_UNTRUSTED_BOUNDARY=0.

Cost: about 154 bytes per tool result plus one system note.

---

Evidence model

Recording MITM proxy

A recording proxy (:8788) with a generated CA traces every Bash/HTTP tool call. Request/response evidence can be bound to a finding. The proxy:

· generates a local CA at first start;
· traces every tool call that uses the proxy;
· stores request/response blobs for later binding and replay;
· trusts only Seth's recording CA SPKI pin rather than disabling certificate verification.

Findings with evidence

Findings carry:

· a POE level (proof-of-exploit strength);
· a verification status (unverified / verified / fixed / cannot_confirm);
· a note;
· optional verbatim evidence quotes bound to a captured request/response.

A finding is verified only when a bound proof/response and verbatim evidence quotes support it. Gzip/deflate bodies are decoded before the quote check. The findings view supports bulk status updates, and reports show each finding's proof strength next to its status.

Traffic replay

Open a captured exchange and replay the recorded request (method, URL, headers, stored body) from the traffic detail. Replay is disabled while only the body preview is loaded.

Vulnerability retest loop

A dedicated retester agent re-runs a finding with optional fixed-version/conditions, records still_reproducible / fixed / cannot_confirm, and can move the finding to fixed automatically. Original evidence and reports are preserved.

Traffic storage

Traffic snapshots are kept encrypted at rest. data/ stores spilled HTTP/TCP traffic blobs, LLM transcripts, task working files, and local task archives. Heavy workloads can fill the host disk if data/ is on a small volume; mount it on a suitably sized volume.

---

Persistence and deployment

PostgreSQL

PostgreSQL is the primary store and the only external dependency. The schema has two parts:

· Asset graph tables — companies, assets.
· Exploration graph tables — tasks, exploration_nodes, exploration_edges, exploration_anchors.

Migrations are applied at startup: an embedded schema baseline, then any pending numbered migration from migrations/, in order, each in its own transaction. Restarting the new binary is the upgrade.

Connection is configured by SETH_PG_DSN (full URL, percent-encoded by the operator) or the individual SETH_PG_* parts (recommended when the password contains URL-special characters; the program percent-encodes the user and password and removes SETH_PG_PASSWORD from the environment at startup):

· SETH_PG_HOST
· SETH_PG_PORT (default 5432)
· SETH_PG_USER
· SETH_PG_PASSWORD (raw, not URL-encoded)
· SETH_PG_DBNAME
· SETH_PG_SSLMODE (disable, require, verify-ca, verify-full)

SQLite (optional)

For simple engagements, the state layer can persist to SQLite: easy inspection, portable output, durable local state. The backend is selected in runtime configuration. PostgreSQL remains the primary backend for multi-agent and long-running engagements.

Single-binary deployment

The release artifact is a single binary. The optional UI is embedded via rust-embed at build time (--features embed-ui). PostgreSQL is the only external dependency. Release archives ship with SHA256SUMS, a CycloneDX SBOM, and build provenance attestations.

External PostgreSQL

To run against an external PostgreSQL instance, set the SETH_PG_* variables and restart. There is no runtime database switcher: the database is startup configuration and the system's single source of truth.

Reverse proxy deployment

The API and SSE stream share port 8787 (default 127.0.0.1:8787). To expose only 443:

· keep 8787 internal;
· disable buffering on the proxy (proxy_buffering off; proxy_cache off;);
· set long read timeouts for SSE;
· redirect plain HTTP first;
· set SETH_TRUSTED_PROXIES (comma-separated CIDRs, empty by default) to the address Seth sees the proxy connect from, so login rate limiting attributes clients correctly and Strict-Transport-Security is sent only when the request is known to be HTTPS.

Trust only proxies you run: a trusted peer can claim any client address.

Backups

Back up the database and the keys/ directory together. Stored secrets (LLM API keys, proxies, gateway custom headers, MCP environment, task credentials, notification config, search keys, custom-tool execution specs, capture-proxy rewrite rules, traffic snapshots) are encrypted with the key in keys/secret.key (generated at first start, mode 0600, next to jwt.key). A database backup without that key cannot restore those secrets.

---

Repository layout

```
Seth.rs/
├── Cargo.toml                  # workspace root
├── LICENSE                     # Apache-2.0
├── NOTICE                      # attribution + clean-room statement
├── DESIGN.md                   # design record (dual graphs, policy, budgets)
├── README.md
├── rustfmt.toml
├── .github/workflows/ci.yml
├── crates/
│   ├── core/                   # domain types: graphs, policy, approvals, audit
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── graph.rs
│   │       ├── policy.rs
│   │       ├── approval.rs
│   │       ├── audit.rs
│   │       └── scope.rs
│   ├── engine/                 # planner/worker loop, intent queue
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── scheduler.rs
│   │       ├── intent_queue.rs
│   │       └── worker.rs
│   ├── agents/                 # planner, worker, retester, correlator
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── planner.rs
│   │       ├── worker.rs
│   │       ├── retester.rs
│   │       └── correlator.rs
│   ├── skills/                 # skill registry + tool wrappers
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── registry.rs
│   │       └── nmap.rs
│   ├── llm/                    # providers, rotation, budgets, usage ledger
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── provider.rs
│   │       ├── rotation.rs
│   │       ├── budget.rs
│   │       └── usage.rs
│   ├── proxy/                  # recording MITM proxy, CA, capture, replay
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── ca.rs
│   │       ├── capture.rs
│   │       └── replay.rs
│   ├── storage/                # sqlx pool, repositories, migrations
│   │   ├── migrations/
│   │   │   └── 0001_dual_graph.sql
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── pool.rs
│   │       └── repos.rs
│   └── report/                 # JSON, Markdown, HTML renderers
│       └── src/
│           ├── lib.rs
│           ├── json.rs
│           ├── markdown.rs
│           └── html.rs
└── cli/
    ├── Cargo.toml
    └── src/main.rs             # binary: seth
```

---

Configuration

Seth.rs uses a YAML engagement file (or environment variables for the database and runtime knobs).

A typical engagement defines:

· engagement metadata;
· scope definitions;
· runtime settings;
· download settings;
· approval mode;
· plugin definitions;
· domain-specific sections for AD and cloud workflows.

Example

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
  state_backend: "postgres"      # or "sqlite"
  sqlite_path: "workspace/seth.db"

noise:
  profile: "balanced"            # quiet | balanced | aggressive | off

budgets:
  task_tokens: 2_000_000
  task_turns: 200
  intent_tokens: 100_000
  intent_turns: 20

approvals:
  mode: "interactive"            # interactive | auto | deny
  operator_name: null
  prompt_timeout_seconds: null

plugins: []
```

Environment variables (selection)

Variable Purpose
SETH_PG_* / SETH_PG_DSN PostgreSQL connection
SETH_LLM_PROVIDER anthropic | openai | openai-compatible | ollama
SETH_LLM_MODEL, SETH_LLM_BASE_URL, SETH_LLM_API_KEY LLM client
SETH_TASK_BUDGET_TOKENS, SETH_TASK_BUDGET_TURNS Task budget
SETH_INTENT_BUDGET_TOKENS, SETH_INTENT_BUDGET_TURNS Intent budget
SETH_NOISE_PROFILE quiet | balanced | aggressive | off
SETH_UNTRUSTED_BOUNDARY 0 disables the prompt-injection boundary
SETH_TRUSTED_PROXIES Comma-separated CIDRs for correct client attribution
SETH_SECRET_KEY 32-byte key (base64 or hex) for secrets at rest
SETH_BIND_ADDR Bind address (default 127.0.0.1)

---

CLI

```
seth validate --config engagement.yml
seth run      --config engagement.yml
seth workspace --config engagement.yml
seth workspace --config engagement.yml --subdirectory downloads
```

· validate — parses the engagement file, evaluates scope and policy definitions, and reports configuration errors before any tool runs.
· run — executes the engagement: initializes workspace and logging, evaluates policy, queues agent execution, handles failures gracefully, persists final state, emits reports.
· workspace — inspects the working directory: downloads, exports (including attack-graph JSON/DOT), reports, state.

The workspace manager creates and maintains a structured working directory with dedicated subdirectories for downloads, exports, reports, and state.

---

Extensibility

Adding a new agent

Create a file under crates/agents/src/, implement the Agent trait, and register it with the orchestrator. An agent declares its name and implements run(), dispatching to skills where applicable.

Adding a new skill

Create a file under crates/skills/src/, implement the Skill trait, declare name, risk, and requires_approval, and implement execute(). Register the skill with the orchestrator's SkillRegistry. Scope and approval enforcement is handled centrally by the agent's run_skill — a skill does not call the policy layer itself.

Adding a new graph correlator

If a new skill introduces a finding type the graph engine doesn't recognize, add an extractor in seth_core::graph and map it in the extractor registry. Everything else — building, path-finding, scoring, export — works against the resulting typed entities without further changes.

Adding a new tool wrapper

Create a file under crates/skills/src/, implement the Tool trait, and implement run(). Tool wrappers normalize external utility output into structured observations.

Plugins

Use the plugin loader to dynamically load additional modules without rewriting the orchestrator.

---

Security properties

Seth.rs is an offensive-security tool. It is provided for lawful, authorized security testing and research only.

Operational properties

· Secrets at rest — LLM keys, proxies, gateway headers, MCP environment, task credentials, notification config, chat bot token, search keys, proxies, custom-tool execution specs, capture-proxy rewrite rules, and traffic evidence snapshots are encrypted with AES-256-GCM using keys/secret.key (or SETH_SECRET_KEY). Seth refuses to start when encrypted data exists and no usable key is available.
· First-run claim — /setup requires a one-time token printed at startup; the UI binds to 127.0.0.1 by default.
· Login protection — 10 attempts per minute per client IP, with SETH_TRUSTED_PROXIES for correct client attribution behind a reverse proxy.
· Untrusted tool output — framed as data for every agent by default (prompt-injection boundary).
· Release integrity — SHA-256 sums, CycloneDX SBOM, and build provenance attestations for release archives.
· Fail-closed policy — unparseable targets, ambiguous rules, and missing scope definitions are denials.

Operator responsibilities

Operators are responsible for obtaining proper authorization, defining scope accurately, respecting legal and contractual boundaries, handling collected data responsibly, and protecting logs, reports, and artifacts. Seth.rs includes policy enforcement, centralized approval gating, and audit logging to support disciplined operation, but none of this is a substitute for authorization, judgment, or operational oversight.

---

Clean-room boundary

Seth.rs is a clean-room implementation.

· Architectural inspiration: ARTEX (AGPL-3.0) and Pandora.
· No source code from either project was copied, adapted, or translated.
· Design ideas were derived solely from their public READMEs and documentation.
· DESIGN.md records the model in original wording; the clean-room boundary is documented in NOTICE.

Seth.rs is licensed under Apache-2.0 and is independent of the licenses of the projects it draws architectural inspiration from.

---

Roadmap

M0 — workspace skeleton (current)

· Cargo workspace, crate layout, CI, license, NOTICE, DESIGN.md.

M1 — storage and dual-graph schema

· sqlx pool, embedded baseline + numbered migrations.
· Asset graph and exploration graph repositories.
· CLI: task create, graph dump.

M2 — policy and approval control plane

· Policy evaluator: allowlist, forbidden actions, scope (CIDR/hostname/wildcard), fail-closed approval.
· Argv-prefix matcher (simple-command-only semantics).
· Append-only fsync'd audit log.

M3 — one agent, one tool, one provider

· Planner + worker loop with a single skill (nmap) and a single LLM provider.
· End-to-end closed loop: goal → intent → skill → tool → fact → graph → planner.

M4 — dual-graph correlation and graph agent

· Typed entity extraction, BFS pathfinding, multi-factor scoring, chokepoints.
· Export to JSON, Graphviz DOT, and Markdown.

M5 — evidence

· Recording MITM proxy with generated CA.
· Evidence binding to findings, verification status, verbatim quotes.
· Traffic replay and retest loop.

M6 — hardening

· Token/turn budgets and forced wrap-up.
· Noise governor and low-and-slow prompt block.
· Untrusted-output boundary.
· Secrets at rest, first-run token, login rate limiting.

M7 — packaging

· Single binary with embedded static UI.
· Docker scanner toolchain image.
· Release artifacts: zips, SHA256SUMS, SBOM, provenance.

Future enhancements

· REST API control plane and daemon mode.
· Scheduled task execution.
· Secrets and log analysis agents.
· Enhanced HTML reporting with embedded attack-path visualization.
· Deeper AD tooling integration (NetExec, PowerView-style collectors).
· Broader cloud CLI collectors (AWS, Azure, GCP).
· Richer graph correlators for additional finding types.
· Plugin ecosystem.

---

Development

```bash
# check
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# run the CLI
cargo run -p seth-cli -- validate --config engagement.yml
```

Prerequisites

· Rust 1.75+ (stable)
· PostgreSQL 16+ for storage work
· nmap installed locally if using the recon skill

Repository conventions

· crates/core holds domain types only; no I/O.
· crates/storage is the only crate that talks to the database.
· crates/engine owns scheduling; it does not execute tools directly.
· crates/skills is the only crate that spawns external processes.
· crates/llm is the only crate that makes LLM network calls.
· Policy enforcement lives in crates/core::policy and is called by agents, never by skills.

---

License

Apache License 2.0. See LICENSE and NOTICE.

Seth.rs is provided for lawful, authorized security testing and research purposes only. Do not use this project against systems you do not own or do not have explicit permission to assess.

---

Disclaimer

This project is provided "as is", without any express or implied warranty. The authors and contributors are not liable for any direct or indirect loss, data loss, system damage, or legal dispute caused by the use of this tool (whether used properly or not). Downloading, installing, or using this project means you have read, understood, and agreed to all of the above terms.