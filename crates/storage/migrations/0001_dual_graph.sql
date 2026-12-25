-- Asset graph (shared, company-scoped)
CREATE TABLE companies (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TYPE asset_kind AS ENUM (
    'root_domain','subdomain','ip','service','app','endpoint'
);

CREATE TABLE assets (
    id UUID PRIMARY KEY,
    company_id UUID NOT NULL REFERENCES companies(id),
    kind asset_kind NOT NULL,
    value TEXT NOT NULL,
    dedup_key TEXT NOT NULL,
    parent_id UUID REFERENCES assets(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (company_id, dedup_key)
);

-- Exploration graph (per task)
CREATE TYPE exploration_kind AS ENUM (
    'goal','intent','fact','finding','hint'
);

CREATE TYPE exploration_edge AS ENUM (
    'spawns','derived_from','yields','proves'
);

CREATE TABLE tasks (
    id UUID PRIMARY KEY,
    company_id UUID NOT NULL REFERENCES companies(id),
    goal TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE exploration_nodes (
    id UUID PRIMARY KEY,
    task_id UUID NOT NULL REFERENCES tasks(id),
    kind exploration_kind NOT NULL,
    body JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE exploration_edges (
    id UUID PRIMARY KEY,
    task_id UUID NOT NULL REFERENCES tasks(id),
    src_id UUID NOT NULL REFERENCES exploration_nodes(id),
    dst_id UUID NOT NULL REFERENCES exploration_nodes(id),
    kind exploration_edge NOT NULL
);

-- Anchors: link exploration nodes to assets
CREATE TABLE exploration_anchors (
    exploration_node_id UUID NOT NULL REFERENCES exploration_nodes(id),
    asset_id UUID NOT NULL REFERENCES assets(id),
    PRIMARY KEY (exploration_node_id, asset_id)
);

CREATE INDEX ON exploration_nodes (task_id, kind);
CREATE INDEX ON exploration_edges (task_id, src_id);
CREATE INDEX ON exploration_anchors (asset_id);