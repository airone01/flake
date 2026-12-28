// Command ft_alive watches whether 42 campus infrastructure is actually up by
// counting live login sessions through the 42 API, and exposes the result as
// Prometheus metrics and JSON.
//
// Usage:
//
//	ft_alive serve   # daemon: poll on an interval, serve /metrics and /status
//	ft_alive check   # one sweep, print a table, exit non-zero if any campus is down
//
// Credentials come from a 42 OAuth application (client-credentials flow):
//
//	FT_ALIVE_CLIENT_ID            application UID
//	FT_ALIVE_CLIENT_SECRET        application secret, or
//	FT_ALIVE_CLIENT_SECRET_FILE   a file holding the secret (seed only)
//
// The 42 API has no way to rotate an application secret programmatically, and
// those secrets rotate often, so ft_alive is built to take a new one at runtime:
//
//   - serve starts even with no secret (it just can't poll until it has one);
//   - FT_ALIVE_ADMIN_TOKEN[_FILE] guards an admin endpoint;
//   - POST /admin/credentials pushes a fresh secret without a restart;
//   - FT_ALIVE_CREDENTIALS_STORE, if set, persists the pushed secret (0600) so
//     it survives restarts and takes precedence over the env/file seed.
//
// The access token itself is rotated automatically: it is re-fetched before it
// expires and on a 401.
package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"syscall"
	"text/tabwriter"
	"time"

	"ft_alive/internal/ft42"
	"ft_alive/internal/httpapi"
	"ft_alive/internal/monitor"
)

func main() {
	log := slog.New(slog.NewTextHandler(os.Stderr, &slog.HandlerOptions{Level: slog.LevelInfo}))

	fs := flag.NewFlagSet("ft_alive", flag.ExitOnError)
	var (
		listen     = fs.String("listen", env("FT_ALIVE_LISTEN", "127.0.0.1:9142"), "address for the HTTP server (serve)")
		interval   = fs.Duration("interval", envDuration("FT_ALIVE_INTERVAL", 5*time.Minute), "how often to poll each campus")
		baseURL    = fs.String("base-url", env("FT_ALIVE_BASE_URL", ft42.DefaultBaseURL), "42 API base URL")
		clientID   = fs.String("client-id", env("FT_ALIVE_CLIENT_ID", ""), "42 OAuth application UID")
		rate       = fs.Float64("rate", envFloat("FT_ALIVE_RATE", 2), "max API requests per second")
		minActive  = fs.Int("min-active", envInt("FT_ALIVE_MIN_ACTIVE", 1), "active sessions at or above which a campus counts as up")
		startHour  = fs.Int("active-start", envInt("FT_ALIVE_ACTIVE_START", 8), "first local hour a campus is expected busy")
		endHour    = fs.Int("active-end", envInt("FT_ALIVE_ACTIVE_END", 23), "local hour (exclusive) a campus stops being expected busy")
		campusCSV  = fs.String("campuses", env("FT_ALIVE_CAMPUSES", ""), "comma-separated campus IDs to watch (default: all)")
		credsStore = fs.String("credentials-store", env("FT_ALIVE_CREDENTIALS_STORE", ""), "path to persist runtime-set credentials (0600); empty disables persistence")
		grace      = fs.Duration("grace", envDuration("FT_ALIVE_GRACE", 30*time.Minute), "how long a campus must stay low at a busy hour before it is degraded (serve)")
		baseWeeks  = fs.Int("baseline-weeks", envInt("FT_ALIVE_BASELINE_WEEKS", 4), "past weeks the usual session count is taken over")
		baseMin    = fs.Int("baseline-min-weeks", envInt("FT_ALIVE_BASELINE_MIN_WEEKS", 2), "weeks of history an hour needs before its usual count replaces --active-start/--active-end")
		busyAt     = fs.Float64("busy-threshold", envFloat("FT_ALIVE_BUSY_THRESHOLD", 3), "usual session count at or above which an hour counts as busy")
		dropRatio  = fs.Float64("drop-ratio", envFloat("FT_ALIVE_DROP_RATIO", 0.1), "also count a campus as low below this fraction of its usual count (0 disables)")
		baseStore  = fs.String("baseline-store", env("FT_ALIVE_BASELINE_STORE", ""), "path to persist the learned baselines; empty keeps them in memory")
	)
	fs.Usage = func() {
		fmt.Fprintf(os.Stderr, "usage: ft_alive [serve|check] [flags]\n\n")
		fs.PrintDefaults()
	}

	// Optional leading subcommand, then flags.
	args := os.Args[1:]
	cmd := "serve"
	if len(args) > 0 && !strings.HasPrefix(args[0], "-") {
		cmd = args[0]
		args = args[1:]
	}
	_ = fs.Parse(args)

	// Assemble the initial credentials: the persisted store (if any) wins over
	// the env/file seed, so a secret pushed at runtime survives a restart.
	id := *clientID
	secret, err := loadSecret()
	if err != nil {
		log.Error("reading client secret", "err", err)
		os.Exit(1)
	}
	if *credsStore != "" {
		sid, ssec, ok, serr := loadStore(*credsStore)
		switch {
		case serr != nil:
			log.Warn("reading credentials store; falling back to env/file", "err", serr)
		case ok:
			if sid != "" {
				id = sid
			}
			if ssec != "" {
				secret = ssec
			}
		}
	}

	campuses, err := parseCampuses(*campusCSV)
	if err != nil {
		log.Error("invalid --campuses", "err", err)
		os.Exit(1)
	}

	client := ft42.New(id, secret,
		ft42.WithBaseURL(*baseURL),
		ft42.WithRateLimit(*rate),
	)
	// A single check sweep cannot wait out a grace period, so it flags at once.
	if cmd == "check" {
		*grace = 0
	}
	mon := monitor.New(client, monitor.Config{
		Campuses:         campuses,
		Interval:         *interval,
		MinActive:        *minActive,
		ActiveStartHour:  *startHour,
		ActiveEndHour:    *endHour,
		Grace:            *grace,
		BaselineWeeks:    *baseWeeks,
		BaselineMinWeeks: *baseMin,
		BusyThreshold:    *busyAt,
		DropRatio:        *dropRatio,
		BaselineStore:    *baseStore,
	}, log)

	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stop()

	switch cmd {
	case "check":
		if !client.HasCredentials() {
			log.Error("missing credentials; set FT_ALIVE_CLIENT_ID and FT_ALIVE_CLIENT_SECRET or FT_ALIVE_CLIENT_SECRET_FILE")
			os.Exit(1)
		}
		if err := runCheck(ctx, mon); err != nil {
			log.Error("check", "err", err)
			os.Exit(1)
		}
	case "serve":
		adminToken, err := loadAdminToken()
		if err != nil {
			log.Error("reading admin token", "err", err)
			os.Exit(1)
		}

		// Applies a rotated secret at runtime: update the client, persist it (if
		// a store is configured), and poll straight away so readings refresh.
		setCredentials := func(newID, newSecret string) error {
			client.SetCredentials(newID, newSecret)
			if *credsStore != "" {
				if err := saveStore(*credsStore, client.ClientID(), newSecret); err != nil {
					return fmt.Errorf("persisting credentials: %w", err)
				}
			}
			mon.RefreshSoon(ctx)
			log.Info("credentials updated via admin endpoint", "client_id", client.ClientID())
			return nil
		}

		opts := httpapi.Options{
			AdminToken:     adminToken,
			SetCredentials: setCredentials,
			CredentialsStatus: func() (string, bool) {
				return client.ClientID(), client.HasCredentials()
			},
		}

		if client.HasCredentials() {
			log.Info("credentials loaded", "client_id", client.ClientID())
		} else if adminToken != "" {
			log.Warn("starting without 42 credentials; POST them to /admin/credentials")
		} else {
			log.Warn("starting without 42 credentials and without an admin token; set FT_ALIVE_ADMIN_TOKEN to add them at runtime")
		}

		runServe(ctx, log, mon, *listen, opts)
	default:
		fmt.Fprintf(os.Stderr, "unknown command %q (want serve or check)\n", cmd)
		os.Exit(2)
	}
}

func runServe(ctx context.Context, log *slog.Logger, mon *monitor.Monitor, listen string, opts httpapi.Options) {
	srv := &http.Server{Addr: listen, Handler: httpapi.New(mon, opts).Handler()}

	go func() {
		<-ctx.Done()
		sh, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = srv.Shutdown(sh)
	}()
	go mon.Run(ctx)

	log.Info("ft_alive listening", "addr", listen)
	if err := srv.ListenAndServe(); err != nil && err != http.ErrServerClosed {
		log.Error("http server", "err", err)
		os.Exit(1)
	}
}

func runCheck(ctx context.Context, mon *monitor.Monitor) error {
	if err := mon.Refresh(ctx); err != nil {
		return err
	}
	tw := tabwriter.NewWriter(os.Stdout, 0, 2, 2, ' ', 0)
	fmt.Fprintln(tw, "CAMPUS\tID\tSTATE\tACTIVE\tUSUAL\tWINDOW\tNOTE")
	downs := 0
	for _, st := range mon.Snapshot() {
		if st.State == monitor.StateDown {
			downs++
		}
		window := "quiet"
		if st.ExpectedActive {
			window = "busy"
		}
		usual := "-"
		if st.BaselineReady {
			usual = strconv.FormatFloat(st.UsualSessions, 'f', 0, 64)
		}
		note := st.Note
		if st.Error != "" {
			note = st.Error
		}
		fmt.Fprintf(tw, "%s\t%d\t%s\t%d\t%s\t%s\t%s\n",
			st.Campus, st.CampusID, st.State, st.ActiveSessions, usual, window, note)
	}
	_ = tw.Flush()
	if downs > 0 {
		return fmt.Errorf("%d campus(es) down", downs)
	}
	return nil
}

func loadSecret() (string, error) {
	if f := os.Getenv("FT_ALIVE_CLIENT_SECRET_FILE"); f != "" {
		b, err := os.ReadFile(f)
		if err != nil {
			return "", err
		}
		return strings.TrimSpace(string(b)), nil
	}
	return os.Getenv("FT_ALIVE_CLIENT_SECRET"), nil
}

func loadAdminToken() (string, error) {
	if f := os.Getenv("FT_ALIVE_ADMIN_TOKEN_FILE"); f != "" {
		b, err := os.ReadFile(f)
		if err != nil {
			return "", err
		}
		return strings.TrimSpace(string(b)), nil
	}
	return os.Getenv("FT_ALIVE_ADMIN_TOKEN"), nil
}

// credentialsStore is the on-disk shape of the runtime credentials cache.
type credentialsStore struct {
	ClientID     string `json:"client_id"`
	ClientSecret string `json:"client_secret"`
}

// loadStore reads the persisted credentials. A missing file is not an error:
// ok is false and err is nil.
func loadStore(path string) (id, secret string, ok bool, err error) {
	b, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return "", "", false, nil
	}
	if err != nil {
		return "", "", false, err
	}
	var s credentialsStore
	if err := json.Unmarshal(b, &s); err != nil {
		return "", "", false, fmt.Errorf("parsing %s: %w", path, err)
	}
	return s.ClientID, s.ClientSecret, true, nil
}

// saveStore writes the credentials atomically with 0600 permissions.
func saveStore(path, id, secret string) error {
	b, err := json.Marshal(credentialsStore{ClientID: id, ClientSecret: secret})
	if err != nil {
		return err
	}
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, b, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

func parseCampuses(csv string) ([]int, error) {
	csv = strings.TrimSpace(csv)
	if csv == "" {
		return nil, nil
	}
	var out []int
	for _, part := range strings.Split(csv, ",") {
		part = strings.TrimSpace(part)
		if part == "" {
			continue
		}
		n, err := strconv.Atoi(part)
		if err != nil {
			return nil, fmt.Errorf("%q is not a campus id", part)
		}
		out = append(out, n)
	}
	return out, nil
}

func env(k, def string) string {
	if v := os.Getenv(k); v != "" {
		return v
	}
	return def
}

func envInt(k string, def int) int {
	if v := os.Getenv(k); v != "" {
		if n, err := strconv.Atoi(v); err == nil {
			return n
		}
	}
	return def
}

func envFloat(k string, def float64) float64 {
	if v := os.Getenv(k); v != "" {
		if n, err := strconv.ParseFloat(v, 64); err == nil {
			return n
		}
	}
	return def
}

func envDuration(k string, def time.Duration) time.Duration {
	if v := os.Getenv(k); v != "" {
		if d, err := time.ParseDuration(v); err == nil {
			return d
		}
	}
	return def
}
