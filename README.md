# REVA AI Studio

A web platform for REVA University's GPU cluster: students run assigned AI labs and book GPU time, faculty build, run and grade labs, researchers book GPU slices and queue jobs, and administrators allocate the four GPUs and approve requests.

- Backend: Rust (axum, tokio, sqlx, PostgreSQL), a Cargo workspace of small crates.
- Frontend: React and TypeScript (Vite).
- Plugins: core features are Rust crates compiled into the host; extensions can be written in any language (Python, TypeScript, Rust and others) through the plugin protocol and SDKs.

## Documents

- [Architecture](docs/ARCHITECTURE.md)
- [Build plan](docs/BUILD_PLAN.md): work packages, waves and the quality bar
- [IT handover](docs/IT_HANDOVER.md): ports, accounts, data held, production config, cut-over and roll-back
- [Design tokens](docs/DESIGN.md)
- [Extensions guide](docs/EXTENSIONS_GUIDE.md): how to build a studio plugin, using the three first-party extensions as worked examples
- [Student guide](docs/guides/STUDENTS.md) and [faculty guide](docs/guides/FACULTY.md): how to use the studio, starting with notebook versions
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
listen = "127.0.0.1:8787"
metrics_listen = "127.0.0.1:9464"
public_url = "https://studio.example.org"
web_dir = "/usr/share/reva-studio/web"

[database]
url_file = "/etc/reva-studio/database_url"

[identity]
adapter = "local"

[[identity.accounts]]
username = "lab.admin"
display_name = "AI Lab Admin"
persona = "admin"
password_file = "/etc/reva-studio/lab_admin_password"

[inference]
adapter = "fake"

[metrics]
adapter = "prometheus"
endpoint = "https://cluster.example.org/prometheus"
token_file = "/etc/reva-studio/prometheus_token"

[monitoring]
gpus = [{ node = "gpu-node-a", index = 0 }, { node = "gpu-node-a", index = 1 }]

[plugins]
enabled = []
```

`[identity]` chooses how people sign in. `adapter = "local"` creates each listed account on first start, reading its password from `password_file`, which must be readable only by the studio's user (mode 0600); an account that already exists is left alone. `adapter = "oidc"` signs people in with Microsoft Entra ID (`issuer`, `client_id`, `client_secret_file`, `access_contact`, and the optional `[identity.groups]` map; without it the studio decides roles and a first sign-in makes a Student). `[inference]` and `[metrics]` each choose a real adapter or `"fake"`; inference has only the fake until the vLLM adapter lands. `web_dir` is optional: when set, the host serves the built web app from it.

`/healthz` and `/readyz` answer on `listen`; Prometheus scrapes `/metrics` on `metrics_listen`.

## Status

Design complete; implementation starting with Wave 0 of the build plan.
