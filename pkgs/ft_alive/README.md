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

| State      | Meaning                                                                                 |
| ---------- | --------------------------------------------------------------------------------------- |
| `up`       | sessions are open, the hour is usually quiet, **or** the campus only just went low      |
| `degraded` | low at an hour the campus is usually busy, for longer than the grace period — look here |
| `down`     | the locations endpoint errors (42 answers `502` for an offline campus)                  |
| `unknown`  | not polled yet                                                                          |

A campus is **low** when it has fewer than `--min-active` sessions, or fewer
than `--drop-ratio` of its usual count (10% by default: 40 sessions where there
are usually 1000 is low too).

**Usual counts are learned per campus.** For each hour of the week, in the
campus's own timezone, ft_alive keeps the mean session count of each of the last
`--baseline-weeks` weeks and uses their median. An hour whose usual count is at
least `--busy-threshold` is busy; below that, an empty campus is normal (a small
campus at 7am, a Sunday night). Until an hour has `--baseline-min-weeks` weeks
of history, the fixed `--active-start`/`--active-end` window decides instead, so
a fresh install behaves as before and gets smarter over the first weeks. Set
`--baseline-store` so a restart keeps what was learned.

**The grace period** (`--grace`, 30 minutes) stops a campus from flapping to
`degraded` on one empty reading: it has to stay low at a busy hour that long.
`ft_alive check` runs a single sweep, so it flags at once.

This is a heuristic, not ground truth. A weekly baseline does not know public
holidays, so an empty campus on a holiday afternoon still turns `degraded` after
the grace period. Treat `degraded` as "worth a look", not "definitely broken".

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

| Flag                   | Env                           | Default          | Meaning                                          |
| ---------------------- | ----------------------------- | ---------------- | ------------------------------------------------ |
| `--listen`             | `FT_ALIVE_LISTEN`             | `127.0.0.1:9142` | HTTP address (serve)                             |
| `--interval`           | `FT_ALIVE_INTERVAL`           | `5m`             | poll period                                      |
| `--campuses`           | `FT_ALIVE_CAMPUSES`           | all campuses     | comma-separated campus IDs to watch              |
| `--min-active`         | `FT_ALIVE_MIN_ACTIVE`         | `1`              | sessions ≥ this ⇒ up                             |
| `--active-start`       | `FT_ALIVE_ACTIVE_START`       | `8`              | first local hour considered busy (until learned) |
| `--active-end`         | `FT_ALIVE_ACTIVE_END`         | `23`             | local hour (exclusive) busy ends (until learned) |
| `--grace`              | `FT_ALIVE_GRACE`              | `30m`            | how long low at a busy hour before `degraded`    |
| `--baseline-weeks`     | `FT_ALIVE_BASELINE_WEEKS`     | `4`              | weeks the usual count is taken over              |
| `--baseline-min-weeks` | `FT_ALIVE_BASELINE_MIN_WEEKS` | `2`              | weeks of history before the usual count is used  |
| `--busy-threshold`     | `FT_ALIVE_BUSY_THRESHOLD`     | `3`              | usual count ≥ this ⇒ the hour is busy            |
| `--drop-ratio`         | `FT_ALIVE_DROP_RATIO`         | `0.1`            | below this fraction of usual ⇒ low (0 disables)  |
| `--baseline-store`     | `FT_ALIVE_BASELINE_STORE`     | _(none)_         | path to persist the learned baselines            |
| `--rate`               | `FT_ALIVE_RATE`               | `2`              | max API requests/second                          |
| `--base-url`           | `FT_ALIVE_BASE_URL`           | 42 API           | API root (tests point this at a fake)            |
| `--credentials-store`  | `FT_ALIVE_CREDENTIALS_STORE`  | _(none)_         | path to persist runtime-set credentials (`0600`) |
| _(none)_               | `FT_ALIVE_ADMIN_TOKEN`        | _(none)_         | bearer token guarding `/admin/credentials`       |
| _(none)_               | `FT_ALIVE_ADMIN_TOKEN_FILE`   | _(none)_         | file holding the admin token                     |

Pinning `--campuses` avoids noise from closed/future campuses that always answer
`502`.

## Endpoints

- `GET /metrics` — Prometheus: `ft_alive_up`, `ft_alive_status`,
  `ft_alive_active_sessions`, `ft_alive_expected_active`,
  `ft_alive_usual_sessions` (once learned),
  `ft_alive_low_since_timestamp_seconds` (while low at a busy hour),
  `ft_alive_last_scrape_timestamp_seconds`, each labelled `campus_id`, `campus`,
  `state`.
- `GET /status` — the same data as JSON, for a dashboard, plus `usual_sessions`,
  `baseline_ready`, `low_since` and a human-readable `note`.
- `GET /healthz` — liveness (always `200` while serving).
- `GET /readyz` — `200` once credentials are set, else `503`.
- `GET|POST /admin/credentials` — read/replace the 42 secret (Bearer auth; only
  present when an admin token is configured).

Point your existing uptime page (`uppies`) or Prometheus at `/metrics` or
`/status` for an infrastructure board that sits beside the website board. For
adding a monitor per campus in Uppies, see [docs/uppies.md](docs/uppies.md).
