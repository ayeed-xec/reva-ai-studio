# REVA AI Studio

A web platform for REVA University's GPU cluster: students run assigned AI labs and book GPU time, faculty build, run and grade labs, researchers book GPU slices and queue jobs, and administrators allocate the four GPUs and approve requests.

- Backend: Rust (axum, tokio, sqlx, PostgreSQL), a Cargo workspace of small crates.
- Frontend: React and TypeScript (Vite).
- Plugins: core features are Rust crates compiled into the host; extensions can be written in any language (Python, TypeScript, Rust and others) through the [plugin protocol](spec/plugin-protocol/README.md) and the SDKs in [`sdk/python`](sdk/python), [`sdk/typescript`](sdk/typescript) and [`sdk/rust`](sdk/rust).

## Documents

- [Architecture](docs/ARCHITECTURE.md)
- [Build plan](docs/BUILD_PLAN.md): work packages, waves and the quality bar
- [Design tokens](docs/DESIGN.md)
- [Clickable prototype](docs/prototype/REVA_AI_Lab_Portal.html)

## Development

The gate in [BUILD_PLAN.md](docs/BUILD_PLAN.md) section 3 runs in CI on every pull request. Locally it needs PostgreSQL 16: tests create and drop their own databases on the server named by `DATABASE_URL`.

```bash
export DATABASE_URL=postgres://postgres:postgres@localhost:5432/studio
```

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo deny check
```

SQL is checked at compile time. Without `DATABASE_URL` the build reads the query data in `.sqlx/`; after changing a query or a migration, apply the migrations to the database above and regenerate it with `cargo sqlx prepare --workspace` (sqlx-cli 0.8).

The host reads its configuration from the path given as its only argument, `/etc/reva-studio/studio.toml` by default:

```toml
[server]
listen = "127.0.0.1:8080"
metrics_listen = "127.0.0.1:9464"

[database]
url_file = "/etc/reva-studio/database_url"

[plugins]
enabled = []
```

`/healthz` and `/readyz` answer on `listen`; Prometheus scrapes `/metrics` on `metrics_listen`.

## Status

Design complete; implementation starting with Wave 0 of the build plan.
