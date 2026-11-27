# Running strout-eval in Docker

One container holds the web UI, the HTTP API and the command line. The database is a SQLite file in a Docker
volume, so it outlives the container and every rebuild of the image. There is no separate database server to run.

```sh
docker compose up --build -d      # build and start; open http://localhost:8787
docker compose logs -f            # what the server prints
docker compose up --build -d      # after changing the code: rebuilds, restarts, results are still there
docker compose down               # stop; results stay in the volume
docker compose down -v            # stop and delete the results
```

The first build compiles everything and takes a few minutes. Later builds reuse the downloaded and compiled
dependencies and only compile what changed.

Needs Docker with Compose 2.24 or newer (any recent Docker Desktop), because the `.env` file is optional.

## Settings

| What | How |
|---|---|
| API keys | `OPENAI_API_KEY` and `ANTHROPIC_API_KEY`, from your shell or from `.env` next to `docker-compose.yml` |
| More keys, endpoints, header secrets | Put them in `.env`: `OPENAI_API_KEY_WORK`, `OPENAI_BASE_URL_WORK`, a `GATEWAY_TOKEN` that a custom header refers to as `${GATEWAY_TOKEN}`. Everything in `.env` reaches the container |
| Port | `STROUT_PORT=9000 docker compose up -d` |
| Time zone of the command line | `TZ=America/Los_Angeles` in `.env`. It only affects names like `Run at 2026-11-26 17:05` printed by the command line; the web UI uses your browser's time zone |
| Mock provider | `STROUT_MOCK=1` in `.env` |

After changing `.env`, run `docker compose up -d` again so the container is recreated with the new values. Keys
added on the Providers page are kept in memory only and are gone after a restart, as without Docker.

The port is published on this machine only (`127.0.0.1`), because the web UI has no login.

A base URL that points at a service on your own machine cannot use `localhost` from inside the container. Use
`http://host.docker.internal:PORT` instead.

## The command line

`scripts/strout-eval-docker` runs `strout-eval` inside the container, so it reads and writes the database the web
UI uses. Use it wherever the docs say `strout-eval`:

```sh
scripts/strout-eval-docker evals
scripts/strout-eval-docker run -d strout-spellings -m openai/gpt-6-luna -m anthropic/claude-haiku-5-5
scripts/strout-eval-docker compare grp_XXXX --json
scripts/strout-eval-docker requests grp_XXXX --failed --json
```

- It works from any folder, and whether or not the service is up. When it is not, it uses a one-off container on
  the same volume.
- Output is not passed through a terminal emulator, so `--json` can be piped as it is.
- API keys are the ones the container was started with.
- File arguments are read inside the container, where the repository is mounted read-only at `/work`. Give them
  relative to the repository root: `scripts/strout-eval-docker datasets add datasets/examples/minimal.yaml`.

To call it as `strout-eval`, link it into a folder on your `PATH`:
`ln -s "$PWD/scripts/strout-eval-docker" /usr/local/bin/strout-eval`.

Do not point a `strout-eval` installed on your machine at the file inside the volume, or mount the same database
file into the container and use it from both sides at once. SQLite's locking is not reliable across the boundary
between your machine and Docker's virtual machine, and the database can be damaged.

## Moving results in and out

`strout-eval backup FILE` writes a complete copy of a database to one file, and is safe while the database is in
use.

Results you already have on this machine, into Docker:

```sh
strout-eval backup /tmp/strout.sqlite                       # copy of ~/.strout-eval/strout-eval.sqlite
docker compose stop
docker compose run --rm -T strout-eval sh -c \
  'rm -f /data/strout-eval.sqlite-wal /data/strout-eval.sqlite-shm; cat > /data/strout-eval.sqlite' < /tmp/strout.sqlite
docker compose up -d
```

This replaces whatever the volume held.

A backup of the database in Docker, onto this machine:

```sh
docker compose exec -T strout-eval sh -c \
  'rm -f /tmp/copy.sqlite && strout-eval backup /tmp/copy.sqlite >&2 && cat /tmp/copy.sqlite' > strout-backup.sqlite
```

## What is in the image

`Dockerfile` has three stages: Node builds the web UI, Rust builds the program (with the built-in datasets, the
model catalog and the dataset schema compiled in), and the final image is Debian slim with the one binary and the
built UI. It runs as an unprivileged user and stores nothing outside `/data`.
