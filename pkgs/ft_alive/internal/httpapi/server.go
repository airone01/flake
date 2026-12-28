// Package httpapi exposes the monitor over HTTP: Prometheus metrics for
// scraping, JSON for a dashboard, and a liveness probe.
package httpapi

import (
	"crypto/subtle"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"

	"ft_alive/internal/monitor"
)

// Options configures the optional admin surface. Leave it zero to serve only the
// read-only endpoints.
type Options struct {
	// AdminToken guards the admin endpoints. If empty, they are not registered
	// at all, so credentials can never be written over HTTP.
	AdminToken string
	// SetCredentials applies new OAuth credentials (and persists/refreshes, as
	// the caller wires it). A blank id keeps the current one. Required for the
	// admin endpoints to be registered.
	SetCredentials func(clientID, clientSecret string) error
	// CredentialsStatus reports the current application UID (never the secret)
	// and whether credentials are configured.
	CredentialsStatus func() (clientID string, configured bool)
}

// Server serves the monitor's current snapshot.
type Server struct {
	mon  *monitor.Monitor
	opts Options
}

// New wraps a monitor. opts may be the zero value.
func New(mon *monitor.Monitor, opts Options) *Server {
	return &Server{mon: mon, opts: opts}
}

func (s *Server) adminEnabled() bool {
	return s.opts.AdminToken != "" && s.opts.SetCredentials != nil
}

// Handler returns the routed HTTP handler.
func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("/healthz", s.healthz)
	mux.HandleFunc("/readyz", s.readyz)
	mux.HandleFunc("/status", s.status)
	mux.HandleFunc("/metrics", s.metrics)
	if s.adminEnabled() {
		mux.HandleFunc("/admin/credentials", s.adminCredentials)
	}
	mux.HandleFunc("/", s.index)
	return mux
}

func (s *Server) healthz(w http.ResponseWriter, _ *http.Request) {
	io.WriteString(w, "ok\n")
}

// readyz is 200 once credentials are set (so the monitor can poll), else 503.
func (s *Server) readyz(w http.ResponseWriter, _ *http.Request) {
	if s.mon.Ready() {
		io.WriteString(w, "ready\n")
		return
	}
	w.WriteHeader(http.StatusServiceUnavailable)
	io.WriteString(w, "waiting for credentials\n")
}

// adminCredentials reports (GET) or replaces (POST/PUT) the 42 OAuth
// credentials. It is only registered when an admin token is configured, and
// every request must carry Authorization: Bearer <admin-token>.
func (s *Server) adminCredentials(w http.ResponseWriter, r *http.Request) {
	if !s.authorized(r) {
		w.Header().Set("WWW-Authenticate", "Bearer")
		http.Error(w, "unauthorized", http.StatusUnauthorized)
		return
	}
	switch r.Method {
	case http.MethodGet:
		id, configured := "", false
		if s.opts.CredentialsStatus != nil {
			id, configured = s.opts.CredentialsStatus()
		}
		w.Header().Set("Content-Type", "application/json; charset=utf-8")
		_ = json.NewEncoder(w).Encode(map[string]any{
			"client_id":  id,
			"configured": configured,
		})
	case http.MethodPost, http.MethodPut:
		var body struct {
			ClientID     string `json:"client_id"`
			ClientSecret string `json:"client_secret"`
		}
		if err := json.NewDecoder(io.LimitReader(r.Body, 1<<16)).Decode(&body); err != nil {
			http.Error(w, "invalid JSON body", http.StatusBadRequest)
			return
		}
		if strings.TrimSpace(body.ClientSecret) == "" {
			http.Error(w, "client_secret is required", http.StatusBadRequest)
			return
		}
		// Pass the secret through untrimmed; only validate that it isn't blank.
		if err := s.opts.SetCredentials(strings.TrimSpace(body.ClientID), body.ClientSecret); err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		w.WriteHeader(http.StatusNoContent)
	default:
		w.Header().Set("Allow", "GET, POST, PUT")
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
	}
}

// authorized does a constant-time comparison of the bearer token.
func (s *Server) authorized(r *http.Request) bool {
	const prefix = "Bearer "
	h := r.Header.Get("Authorization")
	if !strings.HasPrefix(h, prefix) {
		return false
	}
	got := strings.TrimSpace(h[len(prefix):])
	return subtle.ConstantTimeCompare([]byte(got), []byte(s.opts.AdminToken)) == 1
}

func (s *Server) status(w http.ResponseWriter, _ *http.Request) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	enc := json.NewEncoder(w)
	enc.SetIndent("", "  ")
	_ = enc.Encode(s.mon.Snapshot())
}

func (s *Server) index(w http.ResponseWriter, r *http.Request) {
	if r.URL.Path != "/" {
		http.NotFound(w, r)
		return
	}
	lines := "ft_alive — 42 campus infrastructure monitor\n\n" +
		"/status   campus states as JSON\n" +
		"/metrics  Prometheus exposition\n" +
		"/healthz  liveness probe\n" +
		"/readyz   200 once credentials are set, else 503\n"
	if s.adminEnabled() {
		lines += "/admin/credentials  GET/POST the 42 OAuth secret (Bearer auth)\n"
	}
	io.WriteString(w, lines)
}

func (s *Server) metrics(w http.ResponseWriter, _ *http.Request) {
	snap := s.mon.Snapshot()
	w.Header().Set("Content-Type", "text/plain; version=0.0.4; charset=utf-8")

	var b strings.Builder

	help(&b, "ft_alive_up", "1 if the campus appears reachable (up or degraded), else 0.")
	for _, st := range snap {
		reachable := st.State == monitor.StateUp || st.State == monitor.StateDegraded
		line(&b, "ft_alive_up", st, b2i(reachable))
	}

	help(&b, "ft_alive_status", "Campus status: 0 unknown, 1 up, 2 degraded, 3 down.")
	for _, st := range snap {
		line(&b, "ft_alive_status", st, stateCode(st.State))
	}

	help(&b, "ft_alive_active_sessions", "Open login sessions currently reported for the campus.")
	for _, st := range snap {
		line(&b, "ft_alive_active_sessions", st, st.ActiveSessions)
	}

	help(&b, "ft_alive_expected_active", "1 if the campus is usually busy at this hour (learned baseline, or the fixed window until it is ready).")
	for _, st := range snap {
		line(&b, "ft_alive_expected_active", st, b2i(st.ExpectedActive))
	}

	help(&b, "ft_alive_usual_sessions", "Usual open sessions for this hour of the week, once the baseline has enough history.")
	for _, st := range snap {
		if !st.BaselineReady {
			continue
		}
		line(&b, "ft_alive_usual_sessions", st, int(st.UsualSessions+0.5))
	}

	help(&b, "ft_alive_low_since_timestamp_seconds", "Unix time the campus went low at a busy hour; absent when it is not low.")
	for _, st := range snap {
		if st.LowSince.IsZero() {
			continue
		}
		line(&b, "ft_alive_low_since_timestamp_seconds", st, int(st.LowSince.Unix()))
	}

	help(&b, "ft_alive_last_scrape_timestamp_seconds", "Unix time of the last scrape of the campus.")
	for _, st := range snap {
		if st.LastScrape.IsZero() {
			continue
		}
		line(&b, "ft_alive_last_scrape_timestamp_seconds", st, int(st.LastScrape.Unix()))
	}

	io.WriteString(w, b.String())
}

func help(b *strings.Builder, name, text string) {
	fmt.Fprintf(b, "# HELP %s %s\n# TYPE %s gauge\n", name, text, name)
}

func line(b *strings.Builder, name string, st monitor.Status, value int) {
	b.WriteString(name)
	b.WriteString(`{campus_id="`)
	b.WriteString(strconv.Itoa(st.CampusID))
	b.WriteString(`",campus="`)
	b.WriteString(escape(st.Campus))
	b.WriteString(`",state="`)
	b.WriteString(escape(string(st.State)))
	b.WriteString(`"} `)
	b.WriteString(strconv.Itoa(value))
	b.WriteByte('\n')
}

var labelEscaper = strings.NewReplacer(`\`, `\\`, `"`, `\"`, "\n", `\n`)

func escape(s string) string { return labelEscaper.Replace(s) }

func b2i(v bool) int {
	if v {
		return 1
	}
	return 0
}

func stateCode(s monitor.State) int {
	switch s {
	case monitor.StateUp:
		return 1
	case monitor.StateDegraded:
		return 2
	case monitor.StateDown:
		return 3
	default:
		return 0
	}
}
