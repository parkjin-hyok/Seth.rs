# Seth.rs — Design

Clean-room Rust reimplementation of the ARTEX/Pandora architectural
model. Nothing here is copied from their code; all wording is original.

## 1. State model — dual graphs

- Asset graph (shared, company-scoped): root_domain -> subdomain -> ip
  -> service -> app -> endpoint. Containment is parent/child; agents
  submit raw observations, the program deduplicates and attaches.
- Exploration graph (per task): goal / intent / fact / finding / hint
  nodes. Edges: spawns, derived_from, yields, proves.
- Anchors: a join table (exploration_node_id, asset_id) linking the
  two graphs. Powers coverage ("which assets have been tested") and
  lineage ("which intents touched this asset").

## 2. Execution loop

Event-driven. A graph mutation broadcasts a change event; a debounced
planner wake reads current graph state, emits 0..N intents (most wakes
emit 0), workers claim intents from a frontier queue, execute skills,
write facts/assets/findings back, which broadcasts again. The loop
terminates when the planner judges the goal proven or a budget is
exhausted.

## 3. Policy control plane

Every skill invocation passes a central policy evaluator:
agent allowlist, forbidden actions, scope (CIDR / hostname / wildcard,
with blocked-host exclusion inside allowed CIDRs), and fail-closed
approval for actions the skill marks high-risk. High-risk approval
rules may match by string, regex, or argv prefix. An argv-prefix rule
is a token list that matches only a single simple command (no pipes,
lists, redirections, subshells, wrappers, or substitutions); flags are
ignored by construction. Every approval records the decider: human,
rule, model, or system. Decisions append to an fsync'd audit log.

## 4. Budgets and noise

Task-level and intent-level token and turn caps. Near the cap the task
enters forced wrap-up; a worker is not started if the remaining budget
cannot cover its estimate. A per-host noise governor paces outbound
requests (rate, burst, in-flight, jitter, backoff on 429/503) and
supplies low-and-slow flags to scanners. Tool output is framed between
nonce-tagged markers so the model treats it as data.

## 5. Evidence

A recording MITM proxy with a generated CA traces Bash/HTTP tool calls.
Findings may bind a captured request/response as proof and carry a
verification status and verbatim evidence quote. Traffic is replayable;
a retester re-runs a finding and records still-reproducible / fixed /
cannot-confirm.

## 6. Persistence and deployment

PostgreSQL via sqlx migrations; embedded schema baseline plus numbered
migrations applied at startup. Single binary with an optional embedded
static UI; PostgreSQL is the only external dependency. Secrets at rest
encrypted (AES-256-GCM); first-run setup token; login rate limiting
with trusted-proxy CIDR handling.

## 7. Clean-room boundary

See NOTICE. This document describes behavior, not implementation. No
ARTEX or Pandora source was consulted while writing Rust code.