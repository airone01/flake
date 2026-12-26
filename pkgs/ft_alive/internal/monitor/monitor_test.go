package monitor

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"ft_alive/internal/ft42"
)

// fake42 stands in for the 42 API: one open campus with sessions, one busy
// campus with nobody on, and one offline campus that answers 502.
func fake42(t *testing.T) *httptest.Server {
	t.Helper()
	mux := http.NewServeMux()

	mux.HandleFunc("/oauth/token", func(w http.ResponseWriter, _ *http.Request) {
		io.WriteString(w, `{"access_token":"tok","token_type":"bearer","expires_in":7200}`)
	})

	mux.HandleFunc("/v2/campus", func(w http.ResponseWriter, r *http.Request) {
		if p := r.URL.Query().Get("page"); p != "" && p != "1" {
			io.WriteString(w, `[]`) // only one page of campuses
			return
		}
		io.WriteString(w, `[
			{"id":1,"name":"Paris","time_zone":"Europe/Paris"},
			{"id":2,"name":"Quiet","time_zone":"UTC"},
			{"id":3,"name":"Offline","time_zone":"UTC"}
		]`)
	})

	// Active-session totals come from the X-Total header.
	locations := func(total string, status int) http.HandlerFunc {
		return func(w http.ResponseWriter, _ *http.Request) {
			if status != http.StatusOK {
				w.WriteHeader(status)
				io.WriteString(w, "bad gateway")
				return
			}
			w.Header().Set("X-Total", total)
			io.WriteString(w, `[]`)
		}
	}
	mux.HandleFunc("/v2/campus/1/locations", locations("42", http.StatusOK))
	mux.HandleFunc("/v2/campus/2/locations", locations("0", http.StatusOK))
	mux.HandleFunc("/v2/campus/3/locations", locations("", http.StatusBadGateway))

	return httptest.NewServer(mux)
}

func newTestMonitor(t *testing.T, srv *httptest.Server, cfg Config) *Monitor {
	t.Helper()
	client := ft42.New("id", "secret",
		ft42.WithBaseURL(srv.URL),
		ft42.WithRateLimit(1000), // don't throttle tests
	)
	return New(client, cfg, nil)
}

func TestRefreshClassifies(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()

	// Window that always counts as "busy" so campus 2's emptiness is a fault.
	mon := newTestMonitor(t, srv, Config{MinActive: 1, ActiveStartHour: 0, ActiveEndHour: 0})

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := mon.Refresh(ctx); err != nil {
		t.Fatalf("refresh: %v", err)
	}

	want := map[int]struct {
		state  State
		active int
	}{
		1: {StateUp, 42},
		2: {StateDegraded, 0},
		3: {StateDown, 0},
	}
	for _, st := range mon.Snapshot() {
		w, ok := want[st.CampusID]
		if !ok {
			t.Errorf("unexpected campus %d", st.CampusID)
			continue
		}
		if st.State != w.state {
			t.Errorf("campus %d: state = %q, want %q", st.CampusID, st.State, w.state)
		}
		if st.ActiveSessions != w.active {
			t.Errorf("campus %d: active = %d, want %d", st.CampusID, st.ActiveSessions, w.active)
		}
	}
	if len(mon.Snapshot()) != 3 {
		t.Fatalf("got %d campuses, want 3", len(mon.Snapshot()))
	}
}

func TestQuietHoursAreNotDegraded(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()

	// Narrow window that never matches "now" -> everyone is legitimately quiet.
	h := time.Now().UTC().Hour()
	dead := (h + 3) % 24
	mon := newTestMonitor(t, srv, Config{MinActive: 1, ActiveStartHour: dead, ActiveEndHour: (dead + 1) % 24})

	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := mon.Refresh(ctx); err != nil {
		t.Fatalf("refresh: %v", err)
	}
	for _, st := range mon.Snapshot() {
		if st.CampusID == 2 && st.State != StateUp {
			t.Errorf("empty campus outside busy hours = %q, want up", st.State)
		}
		if st.CampusID == 2 && st.ExpectedActive {
			t.Errorf("campus 2 should not be expected-active in dead window")
		}
	}
}

func TestPinnedCampuses(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()

	mon := newTestMonitor(t, srv, Config{Campuses: []int{1, 3}, ActiveStartHour: 0, ActiveEndHour: 0})
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := mon.Refresh(ctx); err != nil {
		t.Fatalf("refresh: %v", err)
	}
	snap := mon.Snapshot()
	if len(snap) != 2 {
		t.Fatalf("got %d campuses, want 2 (pinned)", len(snap))
	}
	if snap[0].CampusID != 1 || snap[1].CampusID != 3 {
		t.Fatalf("pinned set = %d,%d, want 1,3", snap[0].CampusID, snap[1].CampusID)
	}
}

// Example sanity: active count is read straight from X-Total.
func TestActiveSessionsFromHeader(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()
	client := ft42.New("id", "secret", ft42.WithBaseURL(srv.URL), ft42.WithRateLimit(1000))

	n, err := client.ActiveSessions(context.Background(), 1)
	if err != nil {
		t.Fatalf("ActiveSessions: %v", err)
	}
	if n != 42 {
		t.Fatalf("active = %d, want 42", n)
	}

	_, err = client.ActiveSessions(context.Background(), 3)
	if !ft42.IsClosed(err) {
		t.Fatalf("offline campus: IsClosed = false, err = %v", err)
	}
	fmt.Fprint(io.Discard, n)
}
