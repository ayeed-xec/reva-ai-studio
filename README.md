# REVA AI Studio

A web platform for REVA University's GPU cluster: students run assigned AI labs and book GPU time, faculty build, run and grade labs, researchers book GPU slices and queue jobs, and administrators allocate the four GPUs and approve requests.

- Backend: Rust (axum, tokio, sqlx, PostgreSQL), a Cargo workspace of small crates.
- Frontend: React and TypeScript (Vite).
- Plugins: core features are Rust crates compiled into the host; extensions can be written in any language (Python, TypeScript, Rust and others) through the plugin protocol and SDKs.

## Documents

- [Architecture](docs/ARCHITECTURE.md)
- [Build plan](docs/BUILD_PLAN.md): work packages, waves and the quality bar
- [Design tokens](docs/DESIGN.md)
- [Clickable prototype](docs/prototype/REVA_AI_Lab_Portal.html)

## Status

Design complete; implementation starting with Wave 0 of the build plan.
