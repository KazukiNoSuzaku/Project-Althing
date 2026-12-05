# ADR 0002: SQLite with a single-writer actor, DuckDB for analytics

**Status:** Accepted

## Context
The project uses embedded databases instead of a database server. SQLite handles many small reads and writes
very well, but it allows **only one writer at a time**. DuckDB is built for analytical queries over large tables
and is poorly suited to many small concurrent writes.

## Decision
- **SQLite holds all live application data.** It runs in WAL mode, so readers never block the writer and the writer never blocks readers.
- **Reads** go through a pool of read-only connections.
- **Writes** go through a *writer actor*: one Tokio task owns the only write connection. Request handlers send
  it a transaction (an async closure) over an `mpsc` channel and wait for the result on a `oneshot` channel.
  Writes therefore happen one at a time by design, rather than failing with `SQLITE_BUSY` under load.
- **DuckDB is used only for analytics** (trending, ranking signals, admin dashboards). It reads Parquet snapshots
  exported from SQLite and never touches live writes.

## Consequences
- No `database is locked` errors under concurrent load; the queue applies back-pressure when writes pile up.
- Later improvement: the actor can commit several small writes (likes, view counts) in one transaction.
- Write transactions must stay short and must not do network or file I/O inside them.
- Moving to Postgres later would mean writing new implementations of the repository traits; services and handlers would not change.
