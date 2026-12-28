package monitor

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"sort"
	"time"
)

// slotsPerWeek is one slot per local hour of the week, Monday 00:00 first.
const slotsPerWeek = 7 * 24

// slot holds what one campus usually looks like at one hour of the week: the
// mean session count of each past week at that hour, and the running sum of the
// current week.
type slot struct {
	Weeks []float64 `json:"weeks,omitempty"` // completed weeks, oldest first
	Week  int64     `json:"week,omitempty"`  // which week Sum and N belong to
	Sum   float64   `json:"sum,omitempty"`
	N     int       `json:"n,omitempty"`
}

// campusBaseline is the usual session count of one campus, slot by slot.
type campusBaseline struct {
	Slots [slotsPerWeek]slot `json:"slots"`
}

// baselineFile is the on-disk shape of the learned baselines.
type baselineFile struct {
	Version  int                     `json:"version"`
	Campuses map[int]*campusBaseline `json:"campuses"`
}

const baselineVersion = 1

// slotOf returns the hour-of-week slot of t and the week it falls in, both in
// t's location. The week is the number of days since the Unix epoch of that
// week's Monday, so consecutive weeks differ by 7.
func slotOf(t time.Time) (index int, week int64) {
	wd := (int(t.Weekday()) + 6) % 7 // Monday = 0
	index = wd*24 + t.Hour()
	y, m, d := t.Date()
	day := time.Date(y, m, d, 0, 0, 0, 0, time.UTC).Unix() / 86400
	return index, day - int64(wd)
}

// record adds one reading to the slot. A reading from a new week first closes
// the previous week, keeping at most keep completed weeks.
func (s *slot) record(week int64, active, keep int) {
	if s.N > 0 && s.Week != week {
		s.Weeks = append(s.Weeks, s.Sum/float64(s.N))
		if len(s.Weeks) > keep {
			s.Weeks = s.Weeks[len(s.Weeks)-keep:]
		}
		s.Sum, s.N = 0, 0
	}
	s.Week = week
	s.Sum += float64(active)
	s.N++
}

// usual returns the median of the weekly means, counting the current week, and
// how many weeks that median is made of.
func (s *slot) usual() (median float64, weeks int) {
	vals := append([]float64(nil), s.Weeks...)
	if s.N > 0 {
		vals = append(vals, s.Sum/float64(s.N))
	}
	if len(vals) == 0 {
		return 0, 0
	}
	sort.Float64s(vals)
	mid := len(vals) / 2
	if len(vals)%2 == 1 {
		return vals[mid], len(vals)
	}
	return (vals[mid-1] + vals[mid]) / 2, len(vals)
}

// loadBaselines reads the learned baselines. A missing file is not an error and
// yields an empty set, as does a file from another format version.
func loadBaselines(path string) (map[int]*campusBaseline, error) {
	out := map[int]*campusBaseline{}
	if path == "" {
		return out, nil
	}
	b, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return out, nil
	}
	if err != nil {
		return out, err
	}
	var f baselineFile
	if err := json.Unmarshal(b, &f); err != nil {
		return out, fmt.Errorf("parsing %s: %w", path, err)
	}
	if f.Version != baselineVersion || f.Campuses == nil {
		return out, nil
	}
	return f.Campuses, nil
}

// saveBaselines writes the learned baselines atomically.
func saveBaselines(path string, campuses map[int]*campusBaseline) error {
	b, err := json.Marshal(baselineFile{Version: baselineVersion, Campuses: campuses})
	if err != nil {
		return err
	}
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, b, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}
