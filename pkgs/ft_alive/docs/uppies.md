# Adding per-campus monitors in Uppies

`ft_alive` produces the data; [Uppies](https://github.com/schmayterling/uppies)
(the uptime monitor already running on `hercules`) can turn each campus into its
own up/down monitor. This is how.

## Why a keyword monitor

Uppies has **no JSON-query** monitor type, so it can't read `ft_alive`'s
aggregate `/status` and pick out one campus. But its HTTP monitors support a
**must-contain `keyword`**, and `ft_alive`'s `/metrics` prints one stable line
per campus:

```
ft_alive_up{campus_id="1",campus="Paris",state="up"} 1
```

That exact line exists **only while the campus is `up`**. When it goes `down` or
`degraded` the line changes (`state="down"` / `state="degraded"`), the keyword
is no longer found, and Uppies flips the monitor **DOWN**.

So: one Uppies HTTP monitor per campus, all pointing at `ft_alive`'s `/metrics`,
each keyed on that campus's up-line. HTTP status stays `200`; the keyword does
the work.

> **Behaviour:** this treats `degraded` the same as `down` (keyword absent
> either way). That's usually what you want — `degraded` means "suspiciously
> empty during busy hours, look here". If you need them distinguished, add a
> per-campus status endpoint to `ft_alive` (see the end of this doc).

## Prerequisites

- `ft_alive serve` running and reachable from the Uppies host. Run it on
  `hercules` too and Uppies reaches `http://127.0.0.1:9142/metrics`. For another
  host, start it with `FT_ALIVE_LISTEN=0.0.0.0:9142` and open the firewall.
- `ft_alive` must have credentials (see the main README). Until it does,
  `/metrics` is empty and every campus monitor will read as down — monitor
  `ft_alive`'s own `/readyz` (200 when credentialed, else 503) to catch that
  case.
- Don't point Uppies at `/healthz`: it's always `200` and carries no campus
  info.

## Option A — add one by hand (web UI)

New monitor →

- **Type:** HTTP
- **Target (URL):** `http://127.0.0.1:9142/metrics`
- **Keyword:** `ft_alive_up{campus_id="1",campus="Paris",state="up"} 1`
- **Accepted status codes:** leave default `200-299`
- **Interval:** ~`300`s (no faster than `ft_alive`'s 5-minute refresh)

Repeat per campus, changing only the keyword.

## Option B — bulk-create via the Uppies REST API

Use `ft_alive`'s own `/status` to enumerate campuses, and `POST` one monitor
each. Create an API token in the Uppies admin sidebar ("api tokens", needs
`monitors:create`), then:

```sh
UPPIES=http://127.0.0.1:8080
FTA=http://127.0.0.1:9142
TOKEN=uppies_token_here        # monitors:create permission

curl -s "$FTA/status" | jq -c '.[]' | while read -r c; do
  id=$(jq -r '.campus_id' <<<"$c")
  name=$(jq -r '.campus'    <<<"$c")
  keyword="ft_alive_up{campus_id=\"$id\",campus=\"$name\",state=\"up\"} 1"

  curl -s -X POST "$UPPIES/api/v1/monitors" \
    -H "Authorization: Bearer $TOKEN" \
    -H 'Content-Type: application/json' \
    --data "$(jq -n \
        --arg n "42 · $name" \
        --arg t "$FTA/metrics" \
        --arg k "$keyword" \
        '{name:$n, kind:"http", target:$t, keyword:$k,
          accepted_status_codes:"200-299", interval_s:300}')"
  echo
done
```

The `POST` returns `201` with `{"id":"…"}`. The URL field is `target`; auth is
`Authorization: Bearer <token>`.

Two notes:

- **Pin or filter first.** The full campus list includes closed/future campuses
  that always answer `502` → permanently-down monitors. Run `ft_alive` with
  `--campuses 1,7,…` (or `FT_ALIVE_CAMPUSES`) so `/status` lists only the ones
  you want, or filter inside the loop.
- **Campus names:** the keyword embeds the name exactly as `/metrics` prints it.
  42 names are plain, so `.campus` from `/status` matches. If a name ever held a
  `"` or `\`, `/metrics` escapes it (`\"`, `\\`) — in that rare case copy the
  exact line from `/metrics`.

## Bonus — one network-wide light

After the per-campus monitors exist, add a **`group`** monitor: `kind:"group"`,
`member_ids:[…all ids…]`, and `group_rule:"any"` (red if any campus is down) or
`"all"` (red only if the whole network is down).

## Cleaner alternative (needs a small `ft_alive` change)

The keyword trick is the best option with `ft_alive` unchanged. The tidier
design is a per-campus endpoint — e.g. `GET /up/<campus_id>` returning `200`
when up/degraded and `503` when down. Then each Uppies monitor just targets
`…/up/1` and relies on `accepted_status_codes` (no keyword, no name-escaping),
and you control exactly where `degraded` falls. It's a small self-contained
handler; not built yet.
