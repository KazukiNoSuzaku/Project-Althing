# ADR 0003: React frontend, Rust in the browser through WASM

**Status:** Accepted

## Context
The project should showcase Rust, but it also aims for polished UX: smooth animations, accessible components,
virtualized lists and optimistic updates. Rust UI frameworks (Leptos, Dioxus) work, but their component and
animation libraries are less mature.

## Decision
- The UI is built with **React + TypeScript + Tailwind**.
- Rust runs in the browser as a **WASM module** for CPU-heavy work: resizing and compressing images, removing EXIF metadata, cropping, and computing blurhash placeholders.
- The API's TypeScript types are **generated from Rust structs** with `ts-rs`, so the frontend and backend cannot drift apart.

## Consequences
- Rust is used in three places: the server, the browser (WASM) and the shared API contract.
- If evaluators require an all-Rust frontend, Leptos could replace React without changing the backend.
