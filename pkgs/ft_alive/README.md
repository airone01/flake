# ft_alive

A small daemon that answers a question an ordinary uptime page can't: **is a 42
campus's infrastructure actually up?**

A campus's public website (or even the intranet) is usually hosted centrally, so
it can be green while the campus network and cluster are dead — and vice versa.
What really proves the on-site infrastructure works is **people being logged in
at workstations**. `ft_alive` reads that straight from the 42 API:

```
GET /v2/campus/:id/locations?filter[active]=true   # count of open sessions
```

and turns it into a status per campus.

## States

| State      | Meaning                                                                              |
| ---------- | ------------------------------------------------------------------------------------ |
| `up`       | sessions are open, **or** it's outside the campus's busy hours (a quiet 4am cluster) |
| `degraded` | zero/near-zero sessions **during** hours the campus should be busy — look here       |
| `down`     | the locations endpoint errors (42 answers `502` for an offline campus)               |
| `unknown`  | not polled yet                                                                       |

This is a heuristic, not ground truth: "busy hours" is a fixed local-time window
(`--active-start`/`--active-end`), not a learned per-campus baseline. Treat
`degraded` as "worth a look", not "definitely broken". Each campus is evaluated
in its own timezone (from the API).

## Usage

```sh
ft_alive serve    # poll on an interval; serve /metrics, /status, /healthz
ft_alive check    # one sweep, print a table, exit non-zero if any campus is down
```

### Credentials

Create a 42 OAuth application (client-credentials flow). You can supply the
secret at boot, **or start without one and push it at runtime** (see below).

| Variable                      | Meaning                   |
| ----------------------------- | ------------------------- |
| `FT_ALIVE_CLIENT_ID`          | application UID           |
| `FT_ALIVE_CLIENT_SECRET`      | application secret, or…   |
| `FT_ALIVE_CLIENT_SECRET_FILE` | a file holding the secret |

The **access token** is rotated automatically: `ft_alive` re-fetches it before
it expires and on a `401`. The 42 API has **no endpoint to rotate the
application secret** itself — that's manual on the intra OAuth-apps page — so
the secret is treated as a runtime value you can replace without a restart (next
section).

### Secret rotation without a restart

Because 42 app secrets rotate often, `serve` boots even with no secret and lets
you push a new one over HTTP:

- Start with no secret → `/readyz` returns `503` and nothing is polled.
- `POST /admin/credentials` with the new secret → polling resumes immediately.
- With `FT_ALIVE_CREDENTIALS_STORE` set, the pushed secret is persisted (`0600`)
  and reloaded on restart, taking precedence over the env/file seed.

The admin endpoint is **only registered when an admin token is set**, and every
request must carry `Authorization: Bearer <admin-token>`.

```sh
# report current state (never returns the secret)
curl -H "Authorization: Bearer $ADMIN" http://127.0.0.1:9142/admin/credentials

# push a rotated secret (client_id optional; omit to keep the current one)
curl -X POST -H "Authorization: Bearer $ADMIN" -H 'Content-Type: application/json' \
  --data '{"client_id":"u-myapp","client_secret":"the-new-secret"}' \
  http://127.0.0.1:9142/admin/credentials       # 204 on success
```

Keep the listener on loopback (or firewalled) and the admin token in a file —
unlike the 42 secret, the admin token is long-lived.

### Options (flag / env / default)

| Flag                  | Env                          | Default          | Meaning                                          |
| --------------------- | ---------------------------- | ---------------- | ------------------------------------------------ |
| `--listen`            | `FT_ALIVE_LISTEN`            | `127.0.0.1:9142` | HTTP address (serve)                             |
| `--interval`          | `FT_ALIVE_INTERVAL`          | `5m`             | poll period                                      |
| `--campuses`          | `FT_ALIVE_CAMPUSES`          | all campuses     | comma-separated campus IDs to watch              |
| `--min-active`        | `FT_ALIVE_MIN_ACTIVE`        | `1`              | sessions ≥ this ⇒ up                             |
| `--active-start`      | `FT_ALIVE_ACTIVE_START`      | `8`              | first local hour considered busy                 |
| `--active-end`        | `FT_ALIVE_ACTIVE_END`        | `23`             | local hour (exclusive) busy ends                 |
| `--rate`              | `FT_ALIVE_RATE`              | `2`              | max API requests/second                          |
| `--base-url`          | `FT_ALIVE_BASE_URL`          | 42 API           | API root (tests point this at a fake)            |
| `--credentials-store` | `FT_ALIVE_CREDENTIALS_STORE` | _(none)_         | path to persist runtime-set credentials (`0600`) |
| _(none)_              | `FT_ALIVE_ADMIN_TOKEN`       | _(none)_         | bearer token guarding `/admin/credentials`       |
| _(none)_              | `FT_ALIVE_ADMIN_TOKEN_FILE`  | _(none)_         | file holding the admin token                     |

Pinning `--campuses` avoids noise from closed/future campuses that always answer
`502`.

## Endpoints

- `GET /metrics` — Prometheus: `ft_alive_up`, `ft_alive_status`,
  `ft_alive_active_sessions`, `ft_alive_expected_active`,
  `ft_alive_last_scrape_timestamp_seconds`, each labelled `campus_id`, `campus`,
  `state`.
- `GET /status` — the same data as JSON, for a dashboard.
- `GET /healthz` — liveness (always `200` while serving).
- `GET /readyz` — `200` once credentials are set, else `503`.
- `GET|POST /admin/credentials` — read/replace the 42 secret (Bearer auth; only
  present when an admin token is configured).

Point your existing uptime page (`uppies`) or Prometheus at `/metrics` or
`/status` for an infrastructure board that sits beside the website board. For
adding a monitor per campus in Uppies, see [docs/uppies.md](docs/uppies.md).
