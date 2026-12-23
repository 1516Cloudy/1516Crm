CREATE TABLE users (
    id text PRIMARY KEY,
    username text NOT NULL UNIQUE CHECK (username <> ''),
    name text NOT NULL CHECK (name <> ''),
    password_hash text NOT NULL,
    admin boolean NOT NULL DEFAULT false,
    active boolean NOT NULL DEFAULT true,
    failed_attempts integer NOT NULL DEFAULT 0,
    locked_until timestamptz
);

-- Use an explicit projection for all account data sent to a browser.
CREATE VIEW directory AS SELECT id, username, name, admin, active FROM users;

CREATE TABLE sessions (
    token_hash bytea PRIMARY KEY,
    user_id text NOT NULL REFERENCES users(id),
    csrf text NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '12 hours'
);
CREATE INDEX sessions_user ON sessions(user_id);
CREATE INDEX sessions_expiry ON sessions(expires_at);

CREATE TABLE customers (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL UNIQUE CHECK (name <> '')
);

-- A small team's project is one transaction boundary. Its document contains
-- only business data, never grants, credentials or mutable account fields.
CREATE TABLE projects (
    id text PRIMARY KEY,
    name text NOT NULL CHECK (name <> ''),
    customer_id bigint NOT NULL REFERENCES customers(id),
    stage text NOT NULL,
    goal text NOT NULL,
    target date NOT NULL,
    escalation text NOT NULL,
    coordinator text NOT NULL,
    timezone text NOT NULL,
    manager_id text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    archived boolean NOT NULL DEFAULT false,
    data jsonb NOT NULL CHECK (jsonb_typeof(data) = 'object')
);
CREATE TABLE members (
    project_id text NOT NULL REFERENCES projects(id),
    user_id text NOT NULL REFERENCES users(id),
    PRIMARY KEY (project_id, user_id)
);
CREATE INDEX members_user ON members(user_id);
ALTER TABLE projects ADD CONSTRAINT manager_is_member
    FOREIGN KEY (id, manager_id) REFERENCES members(project_id, user_id)
    DEFERRABLE INITIALLY DEFERRED;

CREATE TABLE receipts (
    actor_id text NOT NULL REFERENCES users(id),
    request_id uuid NOT NULL,
    action text NOT NULL,
    project_id text,
    payload_hash bytea NOT NULL,
    PRIMARY KEY (actor_id, request_id)
);
CREATE TABLE audit_log (
    seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at timestamptz NOT NULL DEFAULT now(),
    actor_id text NOT NULL REFERENCES users(id),
    action text NOT NULL,
    project_id text REFERENCES projects(id),
    subject_id text,
    request_id uuid,
    FOREIGN KEY (actor_id, request_id) REFERENCES receipts(actor_id, request_id)
);
CREATE INDEX audit_project ON audit_log(project_id, seq);
