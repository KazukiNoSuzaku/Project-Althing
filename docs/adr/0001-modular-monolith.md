# ADR 0001: Modular monolith

**Status:** Accepted

## Context
Althing needs feeds, messages, search, media and real-time features. A microservice architecture would add
deployment, networking and consistency problems that a single developer cannot justify for a project this size.

## Decision
Ship one Rust binary made of several workspace crates. Crates depend on each other in one direction only
(`domain` ← `storage` ← `api` ← `server`), so the compiler itself rejects a dependency that crosses a boundary
the wrong way. Modules communicate through service interfaces and domain events, never through each other's tables.

## Consequences
- Deployment is one process: easy to run, demo and debug.
- If a module needed to scale on its own later, it could be moved out along an existing crate boundary.
- Outbox events already decouple side effects, so moving them onto a real message queue later would only change their transport.
