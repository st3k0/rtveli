//! Schema migrations, applied in order and tracked in SQLite's `user_version`.
//!
//! Never edit a migration that has shipped: add a new one at the end.

use rusqlite::Connection;

use crate::StoreError;

const MIGRATIONS: &[&str] = &[
    // 1: agents and their conversations.
    r#"
    CREATE TABLE agents (
        id           INTEGER PRIMARY KEY,
        name         TEXT    NOT NULL UNIQUE COLLATE NOCASE,
        instructions TEXT    NOT NULL DEFAULT '',
        provider     TEXT    NOT NULL,          -- JSON rtveli_model::Provider
        folder       TEXT    NOT NULL,
        created_at   INTEGER NOT NULL,          -- unix ms
        updated_at   INTEGER NOT NULL
    ) STRICT;

    CREATE TABLE messages (
        id         INTEGER PRIMARY KEY,
        agent_id   INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        kind       TEXT    NOT NULL,            -- MessageBody::kind(), for queries
        body       TEXT    NOT NULL,            -- JSON rtveli_model::MessageBody
        created_at INTEGER NOT NULL
    ) STRICT;

    CREATE INDEX messages_by_agent ON messages(agent_id, id);
    "#,
    // 2: channels. Each agent gets a direct channel, which takes over its M1 conversation, and
    // messages record their author.
    r#"
    CREATE TABLE channels (
        id         INTEGER PRIMARY KEY,
        kind       TEXT    NOT NULL CHECK (kind IN ('group', 'direct')),
        name       TEXT    NOT NULL COLLATE NOCASE,
        topic      TEXT    NOT NULL DEFAULT '',
        -- A direct channel's agent; it goes with the agent.
        agent_id   INTEGER UNIQUE REFERENCES agents(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        CHECK ((kind = 'direct') = (agent_id IS NOT NULL))
    ) STRICT;

    CREATE UNIQUE INDEX group_channel_names ON channels(name) WHERE kind = 'group';

    CREATE TABLE channel_members (
        channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        agent_id   INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        position   INTEGER NOT NULL,
        PRIMARY KEY (channel_id, agent_id)
    ) STRICT;

    INSERT INTO channels (kind, name, agent_id, created_at, updated_at)
        SELECT 'direct', name, id, created_at, updated_at FROM agents ORDER BY id;
    INSERT INTO channel_members (channel_id, agent_id, position)
        SELECT id, agent_id, 0 FROM channels WHERE kind = 'direct';

    CREATE TABLE messages_v2 (
        id           INTEGER PRIMARY KEY,
        channel_id   INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        author       TEXT    NOT NULL,          -- JSON rtveli_model::Author
        -- The authoring agent, for queries. No foreign key: history outlives its agents.
        author_agent INTEGER,
        kind         TEXT    NOT NULL,
        body         TEXT    NOT NULL,
        created_at   INTEGER NOT NULL
    ) STRICT;

    INSERT INTO messages_v2 (id, channel_id, author, author_agent, kind, body, created_at)
        SELECT m.id,
               c.id,
               CASE WHEN m.kind = 'user' THEN '{"kind":"user"}'
                    ELSE json_object('kind', 'agent', 'id', a.id, 'name', a.name) END,
               CASE WHEN m.kind = 'user' THEN NULL ELSE a.id END,
               m.kind,
               m.body,
               m.created_at
        FROM messages m
        JOIN agents a ON a.id = m.agent_id
        JOIN channels c ON c.agent_id = a.id;

    DROP TABLE messages;
    ALTER TABLE messages_v2 RENAME TO messages;
    CREATE INDEX messages_by_channel ON messages(channel_id, id);
    "#,
    // 3: where an agent carries on when its provider's plan hits a limit.
    r#"
    ALTER TABLE agents ADD COLUMN fallback TEXT;   -- JSON rtveli_model::Provider, or NULL
    "#,
    // 4: workflows and their runs.
    r#"
    CREATE TABLE workflows (
        id         INTEGER PRIMARY KEY,
        name       TEXT    NOT NULL,
        channel_id INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        definition TEXT    NOT NULL,          -- JSON: schedule, steps, enabled
        last_fired INTEGER,                   -- unix ms of the last scheduled run
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    ) STRICT;

    CREATE TABLE workflow_runs (
        id          INTEGER PRIMARY KEY,
        workflow_id INTEGER NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
        trigger     TEXT    NOT NULL CHECK (trigger IN ('schedule', 'manual')),
        status      TEXT    NOT NULL,
        step        INTEGER NOT NULL,
        started_at  INTEGER NOT NULL,
        finished_at INTEGER
    ) STRICT;

    CREATE INDEX workflow_runs_by_workflow ON workflow_runs(workflow_id, id);
    "#,
    // 5: people who use the workspace through the server. Tokens are stored as hashes only.
    r#"
    CREATE TABLE people (
        id         INTEGER PRIMARY KEY,
        name       TEXT    NOT NULL UNIQUE COLLATE NOCASE,
        role       TEXT    NOT NULL CHECK (role IN ('owner', 'member')),
        token_hash TEXT    NOT NULL UNIQUE,
        created_at INTEGER NOT NULL
    ) STRICT;
    "#,
    // 6: how an agent looks and how hard it thinks.
    r#"
    ALTER TABLE agents ADD COLUMN look TEXT;     -- JSON rtveli_model::Look, or NULL for one from the id
    ALTER TABLE agents ADD COLUMN effort TEXT;   -- JSON rtveli_model::Effort, or NULL for the provider's
    "#,
    // 7: agents that work on a branch of their own, and those branches.
    r#"
    ALTER TABLE agents ADD COLUMN isolated INTEGER NOT NULL DEFAULT 0;

    CREATE TABLE branches (
        agent_id     INTEGER PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
        repo         TEXT    NOT NULL,          -- the repository's top folder
        branch       TEXT    NOT NULL,          -- rtveli/ada
        base_branch  TEXT    NOT NULL,
        base_commit  TEXT    NOT NULL,
        worktree     TEXT    NOT NULL,
        created_at   INTEGER NOT NULL
    ) STRICT;
    "#,
    // 8: standing answers to agents' permission questions.
    r#"
    CREATE TABLE permission_rules (
        id          INTEGER PRIMARY KEY,
        agent_id    INTEGER REFERENCES agents(id) ON DELETE CASCADE,   -- NULL: every agent
        pattern     TEXT    NOT NULL,
        allow       INTEGER NOT NULL,
        created_at  INTEGER NOT NULL
    ) STRICT;
    "#,
    // 9: how far each reader has read each channel; reader 0 is the person at this computer,
    // others are people. What's there now counts as read.
    r#"
    CREATE TABLE reads (
        reader      INTEGER NOT NULL,
        channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        message_id  INTEGER NOT NULL,
        PRIMARY KEY (reader, channel_id)
    ) STRICT, WITHOUT ROWID;
    INSERT INTO reads SELECT 0, channel_id, MAX(id) FROM messages GROUP BY channel_id;
    INSERT INTO reads SELECT p.id, m.channel_id, MAX(m.id) FROM people p, messages m GROUP BY p.id, m.channel_id;
    "#,
    // 10: full-text search over what people and agents said, kept in step with `messages`.
    r#"
    CREATE VIRTUAL TABLE message_search USING fts5(text, tokenize = 'unicode61 remove_diacritics 2');
    CREATE TRIGGER message_search_insert AFTER INSERT ON messages WHEN new.kind IN ('user', 'agent', 'error', 'handoff', 'workflow_step', 'approval') BEGIN
        INSERT INTO message_search (rowid, text) VALUES (new.id, coalesce(json_extract(new.body, '$.text'), json_extract(new.body, '$.task'), ''));
    END;
    CREATE TRIGGER message_search_update AFTER UPDATE OF body ON messages BEGIN
        DELETE FROM message_search WHERE rowid = old.id;
        INSERT INTO message_search (rowid, text)
            SELECT new.id, coalesce(json_extract(new.body, '$.text'), json_extract(new.body, '$.task'), '') WHERE new.kind IN ('user', 'agent', 'error', 'handoff', 'workflow_step', 'approval');
    END;
    CREATE TRIGGER message_search_delete AFTER DELETE ON messages BEGIN
        DELETE FROM message_search WHERE rowid = old.id;
    END;
    INSERT INTO message_search (rowid, text)
        SELECT id, coalesce(json_extract(messages.body, '$.text'), json_extract(messages.body, '$.task'), '') FROM messages WHERE kind IN ('user', 'agent', 'error', 'handoff', 'workflow_step', 'approval');
    "#,
    // 11: files people attached to messages; Rtveli keeps a copy of each at `path`.
    r#"
    CREATE TABLE attachments (
        id          INTEGER PRIMARY KEY,
        name        TEXT    NOT NULL,
        size        INTEGER NOT NULL,
        path        TEXT    NOT NULL,
        created_at  INTEGER NOT NULL
    ) STRICT;
    "#,
    // 12: what agents remember across sessions: an agent's notes, or (agent_id NULL) the team's.
    r#"
    CREATE TABLE memories (
        id          INTEGER PRIMARY KEY,
        agent_id    INTEGER REFERENCES agents(id) ON DELETE CASCADE,
        text        TEXT    NOT NULL,
        created_at  INTEGER NOT NULL
    ) STRICT;
    "#,
    // 13: skills, instructions used with a slash; three to start with.
    r#"
    CREATE TABLE skills (
        id          INTEGER PRIMARY KEY,
        name        TEXT    NOT NULL UNIQUE,
        description TEXT    NOT NULL,
        text        TEXT    NOT NULL,
        created_at  INTEGER NOT NULL
    ) STRICT;
    INSERT INTO skills (name, description, text, created_at) VALUES
        ('review', 'Review changes for bugs and risks',
         'Review the changes named below (or, if none are named, your branch''s changes or the uncommitted ones). Look for bugs, missed cases, security problems and changes in behaviour. Run the tests. Reply with what you found, most serious first, each with where it is and how to fix it; say plainly if you found nothing.', 0),
        ('fix-tests', 'Make the failing tests pass',
         'Run the tests, find out why the failing ones fail, and fix the code (not the tests, unless a test is wrong; then say why). Run them again until they pass, and reply with what was wrong and what you changed.', 0),
        ('explain', 'Explain how something works',
         'Explain how the code named below works (or the project, if nothing is named): what it does, the main parts and how they fit, and anything surprising. Read the code first; don''t change anything.', 0);
    "#,
    // 14: each agent's session in each channel, to pick it up again: the provider kind it was on,
    // the agent's own session id, and the last message it was shown.
    r#"
    CREATE TABLE sessions (
        agent_id    INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        provider    TEXT    NOT NULL,
        session_id  TEXT    NOT NULL,
        seen        INTEGER,
        PRIMARY KEY (agent_id, channel_id)
    ) STRICT, WITHOUT ROWID;
    "#,
    // 15: the task board.
    r#"
    CREATE TABLE tasks (
        id          INTEGER PRIMARY KEY,
        title       TEXT    NOT NULL,
        notes       TEXT    NOT NULL,
        assignee_id INTEGER REFERENCES agents(id) ON DELETE SET NULL,
        channel_id  INTEGER REFERENCES channels(id) ON DELETE SET NULL,
        source      TEXT,
        status      TEXT    NOT NULL CHECK (status IN ('todo', 'doing', 'review', 'done')),
        message_id  INTEGER,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL
    ) STRICT;
    "#,
    // 16: webhooks that put tasks on the board, each reached at a secret address (its hash kept).
    r#"
    CREATE TABLE hooks (
        id          INTEGER PRIMARY KEY,
        name        TEXT    NOT NULL,
        token_hash  TEXT    NOT NULL UNIQUE,
        assignee_id INTEGER REFERENCES agents(id) ON DELETE SET NULL,
        channel_id  INTEGER REFERENCES channels(id) ON DELETE SET NULL,
        start       INTEGER NOT NULL,
        created_at  INTEGER NOT NULL
    ) STRICT;
    "#,
    // 17: what turns spend. Each turn's tokens (and cost, where its model has a price) in a
    // ledger kept even when messages go; the turn's last message shows it too. Prices per model.
    r#"
    ALTER TABLE messages ADD COLUMN spent TEXT;
    CREATE TABLE usage (
        id          INTEGER PRIMARY KEY,
        agent_id    INTEGER,
        agent_name  TEXT    NOT NULL,
        channel_id  INTEGER,
        message_id  INTEGER,
        provider    TEXT    NOT NULL,
        model       TEXT    NOT NULL,
        input       INTEGER NOT NULL,
        output      INTEGER NOT NULL,
        cached      INTEGER NOT NULL,
        cost_micros INTEGER,
        at          INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX usage_at ON usage(at);
    CREATE TABLE prices (
        model  TEXT PRIMARY KEY,
        input  REAL NOT NULL,
        output REAL NOT NULL,
        cached REAL
    ) STRICT;
    "#,
    // 18: an agent's own MCP servers, as JSON.
    r#"
    ALTER TABLE agents ADD COLUMN mcp_servers TEXT;
    "#,
    // 19: a group channel's lead, and the message whose turn put a task up (its plan).
    r#"
    ALTER TABLE channels ADD COLUMN lead_id INTEGER REFERENCES agents(id) ON DELETE SET NULL;
    ALTER TABLE tasks ADD COLUMN asked_in INTEGER;
    "#,
    // 20: branches that merge only once reviewed, and the reviews given.
    r#"
    ALTER TABLE agents ADD COLUMN needs_review INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE reviews (
        id        INTEGER PRIMARY KEY,
        agent_id  INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        approved  INTEGER NOT NULL,
        note      TEXT    NOT NULL,
        by_name   TEXT    NOT NULL,
        commit_id TEXT    NOT NULL,
        at        INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX reviews_agent ON reviews(agent_id, id);
    "#,
    // 21: spending caps: the workspace's monthly one (scope 'workspace') and agents' daily ones.
    r#"
    CREATE TABLE budgets (
        scope    TEXT    PRIMARY KEY,
        agent_id INTEGER REFERENCES agents(id) ON DELETE CASCADE,
        kind     TEXT    NOT NULL,
        amount   INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX usage_agent_at ON usage(agent_id, at);
    "#,
    // 22: the activity log: who answered, merged, invited, and what webhooks posted.
    r#"
    CREATE TABLE activity (
        id   INTEGER PRIMARY KEY,
        at   INTEGER NOT NULL,
        who  TEXT    NOT NULL,
        kind TEXT    NOT NULL,
        text TEXT    NOT NULL
    ) STRICT;
    "#,
    // 23: pull requests opened for agents' branches, followed for their checks.
    r#"
    CREATE TABLE pull_requests (
        agent_id INTEGER PRIMARY KEY REFERENCES agents(id) ON DELETE CASCADE,
        data     TEXT    NOT NULL
    ) STRICT;
    "#,
    // 24: agents that propose a plan and wait for approval before they act.
    r#"
    ALTER TABLE agents ADD COLUMN plan_first INTEGER NOT NULL DEFAULT 0;
    "#,
    // 25: agents that may use the person's web browser, through Browse.
    r#"
    ALTER TABLE agents ADD COLUMN browser INTEGER NOT NULL DEFAULT 0;
    "#,
    // 26: "the browser" became the desktop app's browser panel; Browse is a choice under it.
    // Agents that had the browser had Browse, and keep it.
    r#"
    ALTER TABLE agents ADD COLUMN browse INTEGER NOT NULL DEFAULT 0;
    UPDATE agents SET browse = browser;
    "#,
    // 27: runs follow their step by id, so a workflow can branch and be edited mid-run. 0: a run
    // saved before, which goes by its step's place in the list.
    r#"
    ALTER TABLE workflow_runs ADD COLUMN step_id INTEGER NOT NULL DEFAULT 0;
    "#,
    // 28: every step a run goes through, in order, so a run's path can be shown. Runs from
    // before have none.
    r#"
    CREATE TABLE workflow_run_steps (
        run_id      INTEGER NOT NULL REFERENCES workflow_runs(id) ON DELETE CASCADE,
        seq         INTEGER NOT NULL,         -- 0, 1, 2… in the order the run went through them
        step_id     INTEGER NOT NULL,
        number      INTEGER NOT NULL,         -- the step's place in the list when it ran, from 1
        started_at  INTEGER NOT NULL,
        finished_at INTEGER,
        outcome     TEXT    NOT NULL,         -- JSON rtveli_model::StepOutcome
        PRIMARY KEY (run_id, seq)
    ) STRICT;
    "#,
    // 29: a run on a Wait step goes on at this time (Unix milliseconds), across restarts. NULL:
    // it isn't waiting.
    r#"
    ALTER TABLE workflow_runs ADD COLUMN resume_at INTEGER;
    "#,
    // 30: steps that run at once. A run is on one thread, or one per line: JSON
    // Vec<rtveli_model::Thread>, which nothing queries; NULL for runs from before, which are on
    // one thread their step, status and resume_at describe. Each path step names its thread.
    r#"
    ALTER TABLE workflow_runs ADD COLUMN threads TEXT;
    ALTER TABLE workflow_run_steps ADD COLUMN thread INTEGER NOT NULL DEFAULT 0;
    "#,
    // 31: the chats each reader pinned, in the order they pinned them (position, from 0); reader 0
    // is the person at this computer, others are people. A person's pins go with them.
    r#"
    CREATE TABLE pins (
        reader      INTEGER NOT NULL,
        channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        position    INTEGER NOT NULL,
        PRIMARY KEY (reader, channel_id)
    ) STRICT, WITHOUT ROWID;
    CREATE TRIGGER pins_person_delete AFTER DELETE ON people BEGIN
        DELETE FROM pins WHERE reader = old.id;
    END;
    "#,
    // 32: what starts workflows besides schedules. A webhook trigger's secret address (its token's
    // hash kept); where a GitHub trigger's watching starts from (Unix milliseconds), the highest
    // issue or pull request number it has seen, and when its workflow was paused; each workflow's latest deliveries (JSON
    // rtveli_model::Delivery, which nothing queries); and what started a run from one (JSON
    // rtveli_model::TriggerEvent). Those runs keep 'manual' in workflow_runs.trigger, whose CHECK
    // can't change without rebuilding the table and its steps: the event's kind says which.
    r#"
    CREATE TABLE workflow_hooks (
        workflow_id INTEGER PRIMARY KEY REFERENCES workflows(id) ON DELETE CASCADE,
        token_hash  TEXT    NOT NULL UNIQUE,
        created_at  INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE workflow_watches (
        workflow_id INTEGER PRIMARY KEY REFERENCES workflows(id) ON DELETE CASCADE,
        since       INTEGER NOT NULL,
        seen_up_to  INTEGER,
        paused_at   INTEGER                   -- while its workflow is paused: since when
    ) STRICT;
    CREATE TABLE workflow_deliveries (
        id          INTEGER PRIMARY KEY,
        workflow_id INTEGER NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
        delivery    TEXT    NOT NULL
    ) STRICT;
    CREATE INDEX workflow_deliveries_by_workflow ON workflow_deliveries(workflow_id, id);
    ALTER TABLE workflow_runs ADD COLUMN event TEXT;
    "#,
    // 33: the step a run started by hand at, when someone started it there rather than at the
    // first (NULL: the first).
    r#"
    ALTER TABLE workflow_runs ADD COLUMN from_step INTEGER;
    "#,
    // 34: threads, side conversations with one agent started from a message in a chat. Each
    // keeps where it started, whose it is, what it's for and who started it (JSON Author, which
    // nothing queries); the start_threads call it came from; an isolated agent's branch for it,
    // the worktree and the commit it forked at; whether it reported back to the chat once, and
    // how its last run ended. A message in one names it (NULL: the main chat, as everything
    // before was), and goes with it. A thread's sessions are kept beside the channels' ones, and
    // each reader's place in it beside theirs in channels (reader 0 as in `reads`). How many
    // threads an agent works on at once. Each start_threads call (a batch): whose, where, how deep
    // in a chain of handoffs, and whether it's open, waiting to be combined, or closed.
    r#"
    CREATE TABLE threads (
        id          INTEGER PRIMARY KEY,
        channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        parent      INTEGER NOT NULL,
        agent_id    INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        title       TEXT    NOT NULL,
        started_by  TEXT    NOT NULL,
        batch       INTEGER,
        branch      TEXT,
        worktree    TEXT,
        base_commit TEXT,
        archived    INTEGER NOT NULL DEFAULT 0,
        reported    INTEGER NOT NULL DEFAULT 0,
        outcome     TEXT CHECK (outcome IN ('done', 'stopped', 'failed')),
        created_at  INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX threads_by_channel ON threads(channel_id, id);
    ALTER TABLE messages ADD COLUMN thread INTEGER REFERENCES threads(id) ON DELETE CASCADE;
    CREATE INDEX messages_by_thread ON messages(channel_id, thread, id);
    CREATE TABLE thread_sessions (
        agent_id    INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        thread_id   INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        provider    TEXT    NOT NULL,
        session_id  TEXT    NOT NULL,
        seen        INTEGER,
        PRIMARY KEY (agent_id, thread_id)
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE thread_batches (
        id          INTEGER PRIMARY KEY,
        agent_id    INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        depth       INTEGER NOT NULL,
        state       TEXT    NOT NULL CHECK (state IN ('open', 'combine', 'closed'))
    ) STRICT;
    CREATE TABLE thread_reads (
        reader      INTEGER NOT NULL,
        thread_id   INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE,
        message_id  INTEGER NOT NULL,
        PRIMARY KEY (reader, thread_id)
    ) STRICT, WITHOUT ROWID;
    CREATE TRIGGER thread_reads_person_delete AFTER DELETE ON people BEGIN
        DELETE FROM thread_reads WHERE reader = old.id;
    END;
    ALTER TABLE agents ADD COLUMN threads_at_once INTEGER NOT NULL DEFAULT 3;
    "#,
    // 35: the secrets vault. Each secret's name (an environment variable's, so unique as it is),
    // whether every agent gets it or only those in secret_agents (which go with the agent), the
    // hint people see, who set it and when, and its value sealed with the key in vault.key beside
    // the database and bound to the row's id: a random nonce, then the ciphertext and its tag.
    // A backup's copy has no sealed values (NULL), and neither has a row while it's first written.
    r#"
    CREATE TABLE secrets (
        id          INTEGER PRIMARY KEY,
        name        TEXT    NOT NULL UNIQUE,
        everyone    INTEGER NOT NULL,
        hint        TEXT    NOT NULL,
        sealed      BLOB,
        set_by      TEXT    NOT NULL,
        updated_at  INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE secret_agents (
        secret_id   INTEGER NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
        agent_id    INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        PRIMARY KEY (secret_id, agent_id)
    ) STRICT, WITHOUT ROWID;
    "#,
    // 36: compacting an agent's context. How full it may get before Rtveli compacts it between
    // turns, as a percent of the window (NULL: never by itself); and the notes an agent wrote
    // before Rtveli started it afresh, kept with its session until its next first prompt has them
    // (such a row's session_id is empty: there's nothing to pick up again).
    r#"
    ALTER TABLE agents ADD COLUMN compact_at INTEGER DEFAULT 80;
    ALTER TABLE sessions ADD COLUMN notes TEXT;
    ALTER TABLE thread_sessions ADD COLUMN notes TEXT;
    "#,
    // 37: how much an agent may do without asking (`ask_first`, `workspace_only`, `full_access`),
    // and who may ask it on a server (`everyone`, `owners`). Agents from before ask first and are
    // anyone's to ask, as they were.
    r#"
    ALTER TABLE agents ADD COLUMN access TEXT NOT NULL DEFAULT 'ask_first';
    ALTER TABLE agents ADD COLUMN asked_by TEXT NOT NULL DEFAULT 'everyone';
    "#,
    // 38: more accounts per provider, used in turn. Each account's provider (`ProviderKind::id`),
    // name (unique per provider ignoring case), how it signs in (JSON: nothing queries it) and its
    // place in its provider's list. A saved session remembers the account it ran on (NULL: this
    // computer's own sign-in): it can be picked up only on that account.
    r#"
    CREATE TABLE accounts (
        id          INTEGER PRIMARY KEY,
        kind        TEXT    NOT NULL,
        name        TEXT    NOT NULL,
        sign_in     TEXT    NOT NULL,
        position    INTEGER NOT NULL
    ) STRICT;
    CREATE UNIQUE INDEX accounts_name ON accounts (kind, name COLLATE NOCASE);
    ALTER TABLE sessions ADD COLUMN account INTEGER;
    ALTER TABLE thread_sessions ADD COLUMN account INTEGER;
    "#,
];

/// The schema version this build writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

pub fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    migrate_to(conn, SCHEMA_VERSION)
}

/// Apply migrations up to `version` (tests use this to build an old database).
pub(crate) fn migrate_to(conn: &mut Connection, version: i64) -> Result<(), StoreError> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema { found: current, supported: SCHEMA_VERSION });
    }
    let pending = usize::try_from(current).unwrap_or(0);
    let target = usize::try_from(version).unwrap_or(0);
    for (i, sql) in MIGRATIONS.iter().enumerate().take(target).skip(pending) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}
