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

// seed gives campus id a learned usual count at now's hour of the week, made of
// the given weekly means.
func seed(m *Monitor, id int, tz string, now time.Time, weeks ...float64) {
	idx, _ := slotOf(now.In(location(tz)))
	b := m.baselines[id]
	if b == nil {
		b = &campusBaseline{}
		m.baselines[id] = b
	}
	b.Slots[idx].Weeks = weeks
}

func refreshAt(t *testing.T, m *Monitor, now time.Time) map[int]Status {
	t.Helper()
	m.now = func() time.Time { return now }
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if err := m.Refresh(ctx); err != nil {
		t.Fatalf("refresh: %v", err)
	}
	out := map[int]Status{}
	for _, st := range m.Snapshot() {
		out[st.CampusID] = st
	}
	return out
}

func TestGracePeriod(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()
	mon := newTestMonitor(t, srv, Config{MinActive: 1, Grace: 30 * time.Minute})

	t0 := time.Date(2026, 12, 28, 14, 0, 0, 0, time.UTC)
	steps := []struct {
		at   time.Duration
		want State
	}{
		{0, StateUp},                // just went low
		{20 * time.Minute, StateUp}, // still within the grace period
		{31 * time.Minute, StateDegraded},
	}
	for _, s := range steps {
		got := refreshAt(t, mon, t0.Add(s.at))
		if got[2].State != s.want {
			t.Errorf("empty campus at +%s: state = %q, want %q", s.at, got[2].State, s.want)
		}
		if !got[2].LowSince.Equal(t0) {
			t.Errorf("empty campus at +%s: low since %v, want %v", s.at, got[2].LowSince, t0)
		}
		if got[1].State != StateUp || !got[1].LowSince.IsZero() {
			t.Errorf("busy campus at +%s: %q, low since %v", s.at, got[1].State, got[1].LowSince)
		}
	}
}

func TestBaselineQuietHourIsUp(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()
	// Fixed window says always busy, but campus 2 is usually empty at this hour.
	mon := newTestMonitor(t, srv, Config{MinActive: 1, BusyThreshold: 3})
	now := time.Date(2026, 12, 28, 14, 0, 0, 0, time.UTC)
	seed(mon, 2, "UTC", now, 0, 1, 0)

	got := refreshAt(t, mon, now)[2]
	if got.State != StateUp || got.ExpectedActive || !got.BaselineReady {
		t.Fatalf("usually-empty hour: state %q, expected %v, ready %v", got.State, got.ExpectedActive, got.BaselineReady)
	}
}

func TestBaselineDrop(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()
	now := time.Date(2026, 12, 28, 14, 0, 0, 0, time.UTC)

	// Campus 1 has 42 sessions where it usually has 1000: far below usual.
	mon := newTestMonitor(t, srv, Config{MinActive: 1, BusyThreshold: 3, DropRatio: 0.1})
	seed(mon, 1, "Europe/Paris", now, 1000, 900, 1100)
	got := refreshAt(t, mon, now)[1]
	if got.State != StateDegraded || got.UsualSessions != 1000 {
		t.Fatalf("drop: state %q, usual %v, want degraded and 1000", got.State, got.UsualSessions)
	}

	// With the ratio disabled, any open session is enough.
	mon = newTestMonitor(t, srv, Config{MinActive: 1, BusyThreshold: 3})
	seed(mon, 1, "Europe/Paris", now, 1000, 900, 1100)
	if got := refreshAt(t, mon, now)[1]; got.State != StateUp {
		t.Fatalf("drop ratio off: state %q, want up", got.State)
	}
}

func TestBaselineNeedsMinWeeks(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()
	now := time.Date(2026, 12, 28, 14, 0, 0, 0, time.UTC)
	mon := newTestMonitor(t, srv, Config{MinActive: 1, BaselineMinWeeks: 3})
	seed(mon, 2, "UTC", now, 0, 0) // two weeks only: the fixed window still decides
	got := refreshAt(t, mon, now)[2]
	if got.BaselineReady || got.State != StateDegraded {
		t.Fatalf("thin history: ready %v, state %q, want not ready and degraded", got.BaselineReady, got.State)
	}
}

func TestSlotRecordAndMedian(t *testing.T) {
	var s slot
	week := int64(20000)
	for w, vals := range [][]int{{10, 20}, {30}, {50, 50}, {0}, {7}} {
		for _, v := range vals {
			s.record(week+int64(7*w), v, 3)
		}
	}
	// Completed weeks 15, 30, 50, 0 keep the last 3; the current week is 7.
	if want := []float64{30, 50, 0}; fmt.Sprint(s.Weeks) != fmt.Sprint(want) {
		t.Fatalf("weeks = %v, want %v", s.Weeks, want)
	}
	if med, n := s.usual(); med != 18.5 || n != 4 {
		t.Fatalf("usual = %v over %d weeks, want 18.5 over 4", med, n)
	}
}

func TestSlotOf(t *testing.T) {
	mon := time.Date(2026, 12, 28, 0, 30, 0, 0, time.UTC) // a Monday
	sun := time.Date(2027, 1, 3, 23, 59, 0, 0, time.UTC)  // the Sunday after
	nextMon := mon.AddDate(0, 0, 7)
	i0, w0 := slotOf(mon)
	i1, w1 := slotOf(sun)
	i2, w2 := slotOf(nextMon)
	if i0 != 0 || i1 != slotsPerWeek-1 || i2 != 0 {
		t.Fatalf("slots = %d, %d, %d, want 0, %d, 0", i0, i1, i2, slotsPerWeek-1)
	}
	if w0 != w1 || w2 != w0+7 {
		t.Fatalf("weeks = %d, %d, %d, want same, same, +7", w0, w1, w2)
	}
}

func TestBaselinePersists(t *testing.T) {
	srv := fake42(t)
	defer srv.Close()
	store := t.TempDir() + "/baseline.json"
	now := time.Date(2026, 12, 28, 14, 0, 0, 0, time.UTC)

	first := newTestMonitor(t, srv, Config{BaselineStore: store})
	refreshAt(t, first, now)

	second := newTestMonitor(t, srv, Config{BaselineStore: store})
	idx, _ := slotOf(now.In(location("Europe/Paris")))
	b := second.baselines[1]
	if b == nil || b.Slots[idx].N != 1 || b.Slots[idx].Sum != 42 {
		t.Fatalf("reloaded baseline for campus 1 = %+v, want one reading of 42", b)
	}
	if second.baselines[3] != nil {
		t.Fatalf("offline campus should not have learned anything")
	}
}
