FROM rust:1-bookworm AS server
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p studio-server

FROM node:22-bookworm-slim AS web
WORKDIR /src
COPY . .
RUN npm --prefix web ci && npm --prefix web run build && if [ -n "$(find web/dist \( -iname '*prototype*' -o -iname 'REVA_AI_Lab_Portal*' -o -iname 'mockServiceWorker*' \))" ]; then \
      echo "web/dist holds prototype or mock files; release builds must not ship them." >&2; exit 1; fi

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --home-dir /var/lib/reva-studio --create-home studio
COPY --from=server /src/target/release/studio-server /opt/reva-studio/bin/studio-server
COPY --from=web /src/web/dist /opt/reva-studio/web
USER 10001
EXPOSE 8787
ENTRYPOINT ["/opt/reva-studio/bin/studio-server"]
