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
//   - degraded — the campus is low (fewer than MinActive sessions, or far below
//     its usual count) at an hour it is usually busy, and has stayed low for
//     longer than the grace period;
//   - up       — anything else: sessions are open, the hour is usually quiet, or
//     the campus has only just gone low.
//
// "Usually" is learned per campus: for each hour of the week (campus local
// time) the monitor keeps the mean session count of the last few weeks and
// compares against their median. Until an hour has enough weeks of history, a
// fixed local-time window stands in for it.
//
// This is a heuristic, not ground truth: public holidays look like outages to
// a weekly baseline. Treat degraded as "look here", not "definitely broken".
package monitor

import (
	"context"
	"fmt"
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
	CampusID       int    `json:"campus_id"`
	Campus         string `json:"campus"`
	TimeZone       string `json:"time_zone"`
	State          State  `json:"state"`
	ActiveSessions int    `json:"active_sessions"`
	ExpectedActive bool   `json:"expected_active"`
	// UsualSessions is the learned usual count for this hour of the week, set
	// only when BaselineReady.
	UsualSessions float64 `json:"usual_sessions,omitempty"`
	BaselineReady bool    `json:"baseline_ready"`
	// LowSince is when the campus went low at a usually busy hour; zero when it
	// is not low.
	LowSince   time.Time `json:"low_since,omitzero"`
	LastScrape time.Time `json:"last_scrape"`
	Note       string    `json:"note,omitempty"`
	Error      string    `json:"error,omitempty"`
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
	// which a campus is expected to be busy while its baseline is still being
	// learned. Equal values mean "always busy".
	ActiveStartHour int
	ActiveEndHour   int

	// Grace is how long a campus must stay low at a busy hour before it turns
	// degraded. Zero flags it on the first low reading.
	Grace time.Duration
	// BaselineWeeks is how many past weeks the usual count is taken over.
	BaselineWeeks int
	// BaselineMinWeeks is how many weeks of history an hour needs before its
	// usual count replaces the fixed window.
	BaselineMinWeeks int
	// BusyThreshold is the usual count at or above which an hour counts as busy.
	BusyThreshold float64
	// DropRatio also counts a campus as low when its count falls below this
	// fraction of its usual count. Zero disables it.
	DropRatio float64
	// BaselineStore persists the learned baselines; empty keeps them in memory.
	BaselineStore string
}

// Monitor holds the latest status per campus.
type Monitor struct {
	client *ft42.Client
	cfg    Config
	log    *slog.Logger
	now    func() time.Time

	refreshMu sync.Mutex // serializes Refresh so sweeps never overlap
	// Guarded by refreshMu: only Refresh reads and writes them.
	baselines map[int]*campusBaseline
	lowSince  map[int]time.Time

	mu       sync.RWMutex
	statuses map[int]Status
	campuses []ft42.Campus
}

// New builds a Monitor. A nil logger falls back to slog.Default. Learned
// baselines are loaded from cfg.BaselineStore; an unreadable store is logged
// and learning starts over.
func New(client *ft42.Client, cfg Config, log *slog.Logger) *Monitor {
	if cfg.MinActive < 1 {
		cfg.MinActive = 1
	}
	if cfg.Interval <= 0 {
		cfg.Interval = 5 * time.Minute
	}
	if cfg.Grace < 0 {
		cfg.Grace = 0
	}
	if cfg.BaselineWeeks < 1 {
		cfg.BaselineWeeks = 4
	}
	if cfg.BaselineMinWeeks < 1 {
		cfg.BaselineMinWeeks = 2
	}
	if cfg.BusyThreshold <= 0 {
		cfg.BusyThreshold = float64(cfg.MinActive)
	}
	if cfg.DropRatio < 0 {
		cfg.DropRatio = 0
	}
	if log == nil {
		log = slog.Default()
	}
	baselines, err := loadBaselines(cfg.BaselineStore)
	if err != nil {
		log.Warn("reading baseline store; learning from scratch", "err", err)
	}
	return &Monitor{
		client:    client,
		cfg:       cfg,
		log:       log,
		now:       time.Now,
		baselines: baselines,
		lowSince:  map[int]time.Time{},
		statuses:  map[int]Status{},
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
		st := m.classify(c, active, err, m.now())
		m.mu.Lock()
		m.statuses[c.ID] = st
		m.mu.Unlock()
	}
	if m.cfg.BaselineStore != "" {
		if err := saveBaselines(m.cfg.BaselineStore, m.baselines); err != nil {
			m.log.Warn("saving baseline store", "err", err)
		}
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

// classify turns one reading into a status, then adds the reading to the
// campus's baseline. It compares against the baseline as it was before this
// reading. Called only from Refresh, under refreshMu.
func (m *Monitor) classify(c ft42.Campus, active int, err error, now time.Time) Status {
	local := now.In(location(c.TimeZone))
	idx, week := slotOf(local)
	b := m.baselines[c.ID]
	var usual float64
	var weeks int
	if b != nil {
		usual, weeks = b.Slots[idx].usual()
	}
	ready := weeks >= m.cfg.BaselineMinWeeks

	st := Status{
		CampusID:       c.ID,
		Campus:         c.Name,
		TimeZone:       c.TimeZone,
		ActiveSessions: active,
		BaselineReady:  ready,
		LastScrape:     now.UTC(),
	}
	if ready {
		st.UsualSessions = usual
		st.ExpectedActive = usual >= m.cfg.BusyThreshold
	} else {
		st.ExpectedActive = m.inWindow(local.Hour())
	}

	if err != nil {
		st.State = StateDown
		st.ActiveSessions = 0
		st.Error = err.Error()
		delete(m.lowSince, c.ID)
		return st
	}

	// A good reading teaches the baseline, whatever the verdict.
	if b == nil {
		b = &campusBaseline{}
		m.baselines[c.ID] = b
	}
	b.Slots[idx].record(week, active, m.cfg.BaselineWeeks)

	low := active < m.cfg.MinActive
	if !low && ready && m.cfg.DropRatio > 0 && float64(active) < m.cfg.DropRatio*usual {
		low = true
	}
	if !low || !st.ExpectedActive {
		// Busy enough, or legitimately quiet at this hour.
		st.State = StateUp
		delete(m.lowSince, c.ID)
		return st
	}

	since, ok := m.lowSince[c.ID]
	if !ok {
		since = now
		m.lowSince[c.ID] = since
	}
	st.LowSince = since.UTC()
	lowFor := now.Sub(since)
	if ready {
		st.Note = fmt.Sprintf("%d sessions, usually %.0f, low for %s", active, usual, lowFor.Round(time.Minute))
	} else {
		st.Note = fmt.Sprintf("%d sessions in busy hours, low for %s", active, lowFor.Round(time.Minute))
	}
	if lowFor >= m.cfg.Grace {
		st.State = StateDegraded
	} else {
		st.State = StateUp // still within the grace period
	}
	return st
}

// location loads a campus timezone, falling back to UTC when it is unknown.
func location(tz string) *time.Location {
	loc, err := time.LoadLocation(tz)
	if err != nil || loc == nil {
		return time.UTC
	}
	return loc
}

// inWindow reports whether a local hour is inside the fixed busy window.
func (m *Monitor) inWindow(h int) bool {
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
