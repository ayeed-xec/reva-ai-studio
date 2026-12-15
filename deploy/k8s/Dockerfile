FROM rust:1-bookworm AS server
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p studio-server -p studio-backup

FROM node:22-bookworm-slim AS web
WORKDIR /src
COPY . .
RUN npm --prefix web ci && npm --prefix web run build && if [ -n "$(find web/dist \( -iname '*prototype*' -o -iname 'REVA_AI_Lab_Portal*' -o -iname 'mockServiceWorker*' \))" ]; then \
      echo "web/dist holds prototype or mock files; release builds must not ship them." >&2; exit 1; fi

FROM python:3.12-bookworm AS lite
RUN apt-get update && apt-get install -y --no-install-recommends nodejs npm && rm -rf /var/lib/apt/lists/*
RUN pip install --no-cache-dir 'jupyterlite-core~=0.6.0' 'jupyterlite-pyodide-kernel~=0.6.0' 'jupyterlab~=4.4.10' && pip download --no-deps --only-binary=:all: -d /wheels 'comm==0.2.3'
COPY deploy/rivo/jupyterlite /src
RUN cd /src/reva-theme && rm -rf node_modules labextension && npm ci --no-audit --no-fund && jupyter labextension build .
RUN mkdir /lite && cp /src/overrides.json /src/jupyter-lite.json /lite/ && cd /lite && jupyter lite build --LiteBuildConfig.federated_extensions=/src/reva-theme/labextension --piplite-wheels /wheels/comm-0.2.3-py3-none-any.whl --pyodide https://github.com/pyodide/pyodide/releases/download/0.27.7/pyodide-0.27.7.tar.bz2 --output-dir /jupyterlite

FROM postgres:16-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --home-dir /var/lib/reva-studio --create-home studio
COPY --from=server /src/target/release/studio-server /opt/reva-studio/bin/studio-server
COPY --from=server /src/target/release/studio-backup /opt/reva-studio/bin/studio-backup
COPY --from=web /src/web/dist /opt/reva-studio/web
COPY --from=lite /jupyterlite /opt/reva-studio/jupyterlite
USER 10001
EXPOSE 8787
ENTRYPOINT ["/opt/reva-studio/bin/studio-server"]
