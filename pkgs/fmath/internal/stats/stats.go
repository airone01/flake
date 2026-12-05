// Package stats keeps per-trick progress across runs, as JSON in the XDG
// data directory.
package stats

import (
	"encoding/json"
	"errors"
	"io/fs"
	"math/rand/v2"
	"os"
	"path/filepath"
	"time"

	"fmath/internal/session"
	"fmath/internal/trick"
)

// Trick is the progress on one trick.
type Trick struct {
	Attempts   int   `json:"attempts"`
	Correct    int   `json:"correct"`
	CorrectMs  int64 `json:"correct_ms"` // total time spent on correct answers
	BestStreak int   `json:"best_streak"`
}

// Accuracy is the share of correct answers, in [0, 1].
func (t Trick) Accuracy() float64 {
	if t.Attempts == 0 {
		return 0
	}
	return float64(t.Correct) / float64(t.Attempts)
}

// AvgTime is the average time of correct answers.
func (t Trick) AvgTime() time.Duration {
	if t.Correct == 0 {
		return 0
	}
	return time.Duration(t.CorrectMs/int64(t.Correct)) * time.Millisecond
}

type Stats struct {
	Tricks map[string]Trick `json:"tricks"`
}

// Path is $XDG_DATA_HOME/fmath/stats.json, or ~/.local/share/fmath/stats.json.
func Path() (string, error) {
	dir := os.Getenv("XDG_DATA_HOME")
	if dir == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return "", err
		}
		dir = filepath.Join(home, ".local", "share")
	}
	return filepath.Join(dir, "fmath", "stats.json"), nil
}

// Load reads stats, starting empty if the file doesn't exist yet.
func Load(path string) (*Stats, error) {
	s := &Stats{Tricks: map[string]Trick{}}
	data, err := os.ReadFile(path)
	if errors.Is(err, fs.ErrNotExist) {
		return s, nil
	}
	if err != nil {
		return nil, err
	}
	if err := json.Unmarshal(data, s); err != nil {
		return nil, err
	}
	if s.Tricks == nil {
		s.Tricks = map[string]Trick{}
	}
	return s, nil
}

// Save writes stats atomically, so a crash never leaves a truncated file.
func (s *Stats) Save(path string) error {
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(s, "", "  ")
	if err != nil {
		return err
	}
	tmp := path + ".tmp"
	if err := os.WriteFile(tmp, data, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

// Record adds a finished drill to the stats of each trick it used.
// Streaks count consecutive right answers on the same trick.
func (s *Stats) Record(sess *session.Session) {
	streaks := map[string]int{}
	for _, r := range sess.Results() {
		id := r.Trick.ID()
		t := s.Tricks[id]
		t.Attempts++
		if r.Correct {
			t.Correct++
			t.CorrectMs += r.Took.Milliseconds()
			streaks[id]++
			t.BestStreak = max(t.BestStreak, streaks[id])
		} else {
			streaks[id] = 0
		}
		s.Tricks[id] = t
	}
}

// Weight is how often a trick should come up in mixed drills: higher
// for tricks with low accuracy or slow answers, and for barely tried ones.
func (s *Stats) Weight(id string) float64 {
	t, ok := s.Tricks[id]
	if !ok || t.Attempts < 5 {
		return 3
	}
	slowness := min(t.AvgTime().Seconds()/5, 2) // 5s per answer counts as 1
	return 1 + 4*(1-t.Accuracy()) + slowness
}

// WeakSpots picks tricks at random, weighted by Weight. It reads the
// stats on every pick, so it follows them as they're updated.
type WeakSpots struct {
	Stats  *Stats
	Tricks []trick.Trick
}

func (w WeakSpots) Pick(r *rand.Rand) trick.Trick {
	total := 0.0
	for _, t := range w.Tricks {
		total += w.Stats.Weight(t.ID())
	}
	x := r.Float64() * total
	for _, t := range w.Tricks {
		x -= w.Stats.Weight(t.ID())
		if x < 0 {
			return t
		}
	}
	return w.Tricks[len(w.Tricks)-1]
}
