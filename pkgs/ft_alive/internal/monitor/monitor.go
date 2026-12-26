// Package monitor polls campuses through the 42 API and turns raw active-session
// counts into a usable up/degraded/down signal.
//
// The reasoning: a campus marketing site or the intranet can be reachable while
// the physical cluster is dead, and vice versa. What actually proves the
// on-site infrastructure works is people being logged in at workstations. So a
// campus counts as:
//
//   - down     — the locations endpoint errors (42 answers 5xx for an offline
//     campus) or the request otherwise fails;
//   - up       — at least MinActive sessions are open, OR we are outside the
//     campus's expected busy hours (a quiet cluster at 4am is not a fault);
//   - degraded — zero/near-zero sessions during hours the campus should be busy,
//     which is the suspicious case worth alerting on.
//
// This is a heuristic, not ground truth: "expected busy" is a fixed local-time
// window, not a learned per-campus baseline. Treat degraded as "look here", not
// "definitely broken".
package monitor

import (
	"context"
	"log/slog"
	"sort"
	"strconv"
	"sync"
	"time"

	"ft_alive/internal/ft42"
)

// State is a campus's computed health.
type State string

const (
	StateUnknown  State = "unknown"
	StateUp       State = "up"
	StateDegraded State = "degraded"
	StateDown     State = "down"
)

// Status is the latest reading for one campus.
type Status struct {
	CampusID       int       `json:"campus_id"`
	Campus         string    `json:"campus"`
	TimeZone       string    `json:"time_zone"`
	State          State     `json:"state"`
	ActiveSessions int       `json:"active_sessions"`
	ExpectedActive bool      `json:"expected_active"`
	LastScrape     time.Time `json:"last_scrape"`
	Error          string    `json:"error,omitempty"`
}

// Config controls polling and classification.
type Config struct {
	// Campuses to watch; empty means every campus the API lists.
	Campuses []int
	// Interval between full sweeps.
	Interval time.Duration
	// MinActive is the session count at or above which a campus counts as up.
	MinActive int
	// ActiveStartHour..ActiveEndHour (local, end exclusive) is the window in
	// which a campus is expected to be busy. Equal values mean "always busy".
	ActiveStartHour int
	ActiveEndHour   int
}

// Monitor holds the latest status per campus.
type Monitor struct {
	client *ft42.Client
	cfg    Config
	log    *slog.Logger

	refreshMu sync.Mutex // serializes Refresh so sweeps never overlap

	mu       sync.RWMutex
	statuses map[int]Status
	campuses []ft42.Campus
}

// New builds a Monitor. A nil logger falls back to slog.Default.
func New(client *ft42.Client, cfg Config, log *slog.Logger) *Monitor {
	if cfg.MinActive < 1 {
		cfg.MinActive = 1
	}
	if cfg.Interval <= 0 {
		cfg.Interval = 5 * time.Minute
	}
	if log == nil {
		log = slog.Default()
	}
	return &Monitor{
		client:   client,
		cfg:      cfg,
		log:      log,
		statuses: map[int]Status{},
	}
}

// Ready reports whether the monitor has credentials to poll with. Until it does,
// sweeps are skipped and the snapshot stays empty.
func (m *Monitor) Ready() bool { return m.client.HasCredentials() }

// Run refreshes immediately, then on every interval until ctx is cancelled.
func (m *Monitor) Run(ctx context.Context) {
	m.tick(ctx)
	t := time.NewTicker(m.cfg.Interval)
	defer t.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-t.C:
			m.tick(ctx)
		}
	}
}

func (m *Monitor) tick(ctx context.Context) {
	if !m.client.HasCredentials() {
		return // nothing to poll until credentials arrive
	}
	if err := m.Refresh(ctx); err != nil && ctx.Err() == nil {
		m.log.Warn("refresh failed", "err", err)
	}
}

// RefreshSoon runs one refresh in the background, bound to ctx. It is used right
// after credentials are set so the first readings appear without waiting for the
// next tick. Refresh is serialized, so this is safe alongside the Run loop.
func (m *Monitor) RefreshSoon(ctx context.Context) {
	go func() {
		if err := m.Refresh(ctx); err != nil && ctx.Err() == nil {
			m.log.Warn("refresh after credential update failed", "err", err)
		}
	}()
}

// Refresh polls every watched campus once. Per-campus failures are recorded as
// a down status rather than aborting the sweep; only campus discovery can
// return an error. Calls are serialized: a second Refresh waits for the first.
func (m *Monitor) Refresh(ctx context.Context) error {
	m.refreshMu.Lock()
	defer m.refreshMu.Unlock()

	if err := m.ensureCampuses(ctx); err != nil {
		return err
	}

	m.mu.RLock()
	campuses := make([]ft42.Campus, len(m.campuses))
	copy(campuses, m.campuses)
	m.mu.RUnlock()

	for _, c := range campuses {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		active, err := m.client.ActiveSessions(ctx, c.ID)
		st := m.classify(c, active, err)
		m.mu.Lock()
		m.statuses[c.ID] = st
		m.mu.Unlock()
	}
	return nil
}

// ensureCampuses fills in the campus list. When the config pins specific IDs we
// look them up once (for names and timezones) and never refetch; otherwise we
// re-list every sweep so new campuses appear.
func (m *Monitor) ensureCampuses(ctx context.Context) error {
	pinned := len(m.cfg.Campuses) > 0

	m.mu.RLock()
	have := len(m.campuses) > 0
	m.mu.RUnlock()
	if pinned && have {
		return nil
	}

	all, err := m.client.Campuses(ctx)
	if err != nil {
		return err
	}

	var list []ft42.Campus
	if pinned {
		byID := make(map[int]ft42.Campus, len(all))
		for _, c := range all {
			byID[c.ID] = c
		}
		for _, id := range m.cfg.Campuses {
			if c, ok := byID[id]; ok {
				list = append(list, c)
			} else {
				// Watch it anyway; it may be a campus the listing omits.
				list = append(list, ft42.Campus{ID: id, Name: "campus-" + strconv.Itoa(id)})
			}
		}
	} else {
		list = all
	}

	m.mu.Lock()
	m.campuses = list
	m.mu.Unlock()
	return nil
}

func (m *Monitor) classify(c ft42.Campus, active int, err error) Status {
	st := Status{
		CampusID:       c.ID,
		Campus:         c.Name,
		TimeZone:       c.TimeZone,
		ActiveSessions: active,
		ExpectedActive: m.expectedActive(c.TimeZone),
		LastScrape:     time.Now().UTC(),
	}
	switch {
	case err != nil:
		st.State = StateDown
		st.ActiveSessions = 0
		st.Error = err.Error()
	case active >= m.cfg.MinActive:
		st.State = StateUp
	case st.ExpectedActive:
		st.State = StateDegraded
	default:
		// Legitimately quiet outside active hours.
		st.State = StateUp
	}
	return st
}

// expectedActive reports whether the campus's local time is inside its busy
// window. An unknown timezone falls back to UTC.
func (m *Monitor) expectedActive(tz string) bool {
	loc, err := time.LoadLocation(tz)
	if err != nil || loc == nil {
		loc = time.UTC
	}
	h := time.Now().In(loc).Hour()
	start, end := m.cfg.ActiveStartHour, m.cfg.ActiveEndHour
	switch {
	case start == end:
		return true // always-on
	case start < end:
		return h >= start && h < end
	default:
		return h >= start || h < end // window wraps midnight
	}
}

// Snapshot returns every current status, sorted by campus ID.
func (m *Monitor) Snapshot() []Status {
	m.mu.RLock()
	defer m.mu.RUnlock()
	out := make([]Status, 0, len(m.statuses))
	for _, s := range m.statuses {
		out = append(out, s)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].CampusID < out[j].CampusID })
	return out
}
