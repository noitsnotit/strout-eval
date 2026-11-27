# strout-eval in one image: the web UI, the HTTP API and the command line.
#
#   docker compose up --build -d        then open http://localhost:8787
#
# Three stages: build the web UI, build the program, then a small image that holds only what runs.
# Results are not kept in the image. They live in the volume mounted at /data, so rebuilding keeps them.

# ---- 1. the web UI -----------------------------------------------------------------------------------
FROM node:22-bookworm-slim AS frontend
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci
COPY frontend/ ./
RUN npm run build

# ---- 2. the program ----------------------------------------------------------------------------------
FROM rust:1-bookworm AS backend
WORKDIR /src
# The binary embeds the built-in datasets, the model catalog and the dataset schema.
COPY catalog/ catalog/
COPY datasets/ datasets/
COPY spec/ spec/
COPY backend/ backend/
WORKDIR /src/backend
# The two caches keep downloaded crates and compiled dependencies between builds, so a rebuild after a
# code change compiles only what changed. The binary is copied out because a cache is not part of the layer.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/backend/target \
    cargo build --release --locked && cp target/release/strout-eval /usr/local/bin/strout-eval

# ---- 3. what runs ------------------------------------------------------------------------------------
FROM debian:bookworm-slim
# tzdata lets TZ give the command line local time. TLS roots are compiled into the binary.
RUN apt-get update && apt-get install -y --no-install-recommends tzdata && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --create-home strout \
    && mkdir -p /data /work && chown strout:strout /data
COPY --from=backend /usr/local/bin/strout-eval /usr/local/bin/strout-eval
COPY --from=frontend /src/frontend/dist /app/frontend

# Listen on every interface of the container; docker-compose.yml publishes the port on this machine only.
ENV STROUT_FRONTEND=/app/frontend \
    STROUT_DB=/data/strout-eval.sqlite \
    STROUT_ADDR=0.0.0.0:8787
USER strout
# Dataset files given to the command line are read from here; docker-compose.yml mounts the repository on it.
WORKDIR /work
VOLUME /data
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
    CMD bash -c 'exec 3<>/dev/tcp/127.0.0.1/8787' || exit 1
CMD ["strout-eval", "serve"]
