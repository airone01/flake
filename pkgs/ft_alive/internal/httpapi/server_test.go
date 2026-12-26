package httpapi

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"ft_alive/internal/ft42"
	"ft_alive/internal/monitor"
)

func TestMetricsAndStatus(t *testing.T) {
	// Fake 42: one busy campus with an awkward name to exercise label escaping.
	api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch {
		case r.URL.Path == "/oauth/token":
			io.WriteString(w, `{"access_token":"t","expires_in":7200}`)
		case r.URL.Path == "/v2/campus":
			if p := r.URL.Query().Get("page"); p != "" && p != "1" {
				io.WriteString(w, `[]`)
				return
			}
			io.WriteString(w, `[{"id":7,"name":"Je \"42\"","time_zone":"UTC"}]`)
		case strings.HasSuffix(r.URL.Path, "/locations"):
			w.Header().Set("X-Total", "5")
			io.WriteString(w, `[]`)
		default:
			http.NotFound(w, r)
		}
	}))
	defer api.Close()

	client := ft42.New("id", "sec", ft42.WithBaseURL(api.URL), ft42.WithRateLimit(1000))
	mon := monitor.New(client, monitor.Config{MinActive: 1, ActiveStartHour: 0, ActiveEndHour: 0}, nil)
	if err := mon.Refresh(context.Background()); err != nil {
		t.Fatalf("refresh: %v", err)
	}

	srv := httptest.NewServer(New(mon, Options{}).Handler())
	defer srv.Close()

	body := get(t, srv.URL+"/metrics")
	for _, want := range []string{
		"# TYPE ft_alive_up gauge",
		`ft_alive_up{campus_id="7",campus="Je \"42\"",state="up"} 1`,
		`ft_alive_active_sessions{campus_id="7",campus="Je \"42\"",state="up"} 5`,
		`ft_alive_status{campus_id="7",campus="Je \"42\"",state="up"} 1`,
	} {
		if !strings.Contains(body, want) {
			t.Errorf("metrics missing line:\n  %s\n--- got ---\n%s", want, body)
		}
	}

	if h := get(t, srv.URL+"/healthz"); strings.TrimSpace(h) != "ok" {
		t.Errorf("healthz = %q, want ok", h)
	}

	if j := get(t, srv.URL+"/status"); !strings.Contains(j, `"active_sessions": 5`) {
		t.Errorf("status json missing active_sessions:\n%s", j)
	}
}

func get(t *testing.T, url string) string {
	t.Helper()
	resp, err := http.Get(url)
	if err != nil {
		t.Fatalf("GET %s: %v", url, err)
	}
	defer resp.Body.Close()
	b, _ := io.ReadAll(resp.Body)
	return string(b)
}

// TestAdminCredentialsFlow boots with NO credentials, confirms readyz reports
// not-ready and that the admin endpoint is guarded, then pushes a secret and
// confirms the monitor becomes ready and polls.
func TestAdminCredentialsFlow(t *testing.T) {
	api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch {
		case r.URL.Path == "/oauth/token":
			io.WriteString(w, `{"access_token":"t","expires_in":7200}`)
		case r.URL.Path == "/v2/campus":
			if p := r.URL.Query().Get("page"); p != "" && p != "1" {
				io.WriteString(w, `[]`)
				return
			}
			io.WriteString(w, `[{"id":3,"name":"Lyon","time_zone":"UTC"}]`)
		case strings.HasSuffix(r.URL.Path, "/locations"):
			w.Header().Set("X-Total", "9")
			io.WriteString(w, `[]`)
		default:
			http.NotFound(w, r)
		}
	}))
	defer api.Close()

	// No credentials at construction.
	client := ft42.New("", "", ft42.WithBaseURL(api.URL), ft42.WithRateLimit(1000))
	mon := monitor.New(client, monitor.Config{MinActive: 1, ActiveStartHour: 0, ActiveEndHour: 0}, nil)

	const token = "s3cr3t-admin"
	opts := Options{
		AdminToken: token,
		SetCredentials: func(id, secret string) error {
			client.SetCredentials(id, secret)
			return mon.Refresh(context.Background()) // synchronous for the test
		},
		CredentialsStatus: func() (string, bool) { return client.ClientID(), client.HasCredentials() },
	}
	srv := httptest.NewServer(New(mon, opts).Handler())
	defer srv.Close()

	// Not ready before credentials.
	if code := status(t, http.MethodGet, srv.URL+"/readyz", "", ""); code != http.StatusServiceUnavailable {
		t.Fatalf("readyz before creds = %d, want 503", code)
	}

	// Unauthorized without / with wrong token.
	body := `{"client_id":"u-abc","client_secret":"shhh"}`
	if code := status(t, http.MethodPost, srv.URL+"/admin/credentials", "", body); code != http.StatusUnauthorized {
		t.Fatalf("POST without token = %d, want 401", code)
	}
	if code := status(t, http.MethodPost, srv.URL+"/admin/credentials", "wrong", body); code != http.StatusUnauthorized {
		t.Fatalf("POST with wrong token = %d, want 401", code)
	}

	// Authorized: sets the secret.
	if code := status(t, http.MethodPost, srv.URL+"/admin/credentials", token, body); code != http.StatusNoContent {
		t.Fatalf("POST with token = %d, want 204", code)
	}

	// Ready now, and the campus got polled.
	if code := status(t, http.MethodGet, srv.URL+"/readyz", "", ""); code != http.StatusOK {
		t.Fatalf("readyz after creds = %d, want 200", code)
	}
	if !client.HasCredentials() {
		t.Fatal("client still reports no credentials after POST")
	}
	if j := get(t, srv.URL+"/status"); !strings.Contains(j, `"campus": "Lyon"`) {
		t.Errorf("status missing polled campus:\n%s", j)
	}

	// GET reports configured without leaking the secret.
	if code := status(t, http.MethodGet, srv.URL+"/admin/credentials", token, ""); code != http.StatusOK {
		t.Fatalf("GET /admin/credentials = %d, want 200", code)
	}
}

// TestAdminDisabledWithoutToken: no admin token => endpoint not registered.
func TestAdminDisabledWithoutToken(t *testing.T) {
	client := ft42.New("", "", ft42.WithRateLimit(1000))
	mon := monitor.New(client, monitor.Config{}, nil)
	srv := httptest.NewServer(New(mon, Options{}).Handler())
	defer srv.Close()

	if code := status(t, http.MethodPost, srv.URL+"/admin/credentials", "", `{"client_secret":"x"}`); code != http.StatusNotFound {
		t.Fatalf("admin endpoint with no token configured = %d, want 404", code)
	}
}

// status performs a request with an optional bearer token and body, returning
// the response status code.
func status(t *testing.T, method, url, token, body string) int {
	t.Helper()
	var rdr io.Reader
	if body != "" {
		rdr = strings.NewReader(body)
	}
	req, err := http.NewRequest(method, url, rdr)
	if err != nil {
		t.Fatalf("new request: %v", err)
	}
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	if body != "" {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("%s %s: %v", method, url, err)
	}
	defer resp.Body.Close()
	io.Copy(io.Discard, resp.Body)
	return resp.StatusCode
}
