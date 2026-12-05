// Package session runs one drill: a fixed number of problems, each from a
// trick chosen by a Picker. It knows nothing about the terminal, so it can
// be tested on its own.
package session

import (
	"math/rand/v2"
	"time"

	"fmath/internal/trick"
)

// Picker chooses the trick of each problem.
type Picker interface {
	Pick(r *rand.Rand) trick.Trick
}

// Single drills one trick.
type Single struct{ Trick trick.Trick }

func (s Single) Pick(*rand.Rand) trick.Trick { return s.Trick }

// Result is one answered problem.
type Result struct {
	Trick   trick.Trick
	Problem trick.Problem
	Given   int
	Correct bool
	Took    time.Duration
}

type Session struct {
	// Name is shown as the drill's title, e.g. the trick's name or "Mixed"
	Name   string
	Picker Picker
	Level  int
	Total  int

	rng          *rand.Rand
	currentTrick trick.Trick
	current      trick.Problem
	shownAt      time.Time
	results      []Result
	streak       int
	best         int
}

// New starts a drill and shows its first problem at `now`.
func New(name string, p Picker, level, total int, rng *rand.Rand, now time.Time) *Session {
	s := &Session{Name: name, Picker: p, Level: level, Total: total, rng: rng}
	s.next(now)
	return s
}

func (s *Session) next(now time.Time) {
	// Avoid asking the same thing twice in a row
	for range 10 {
		t := s.Picker.Pick(s.rng)
		p := t.Generate(s.rng, s.Level)
		if p.Prompt != s.current.Prompt {
			s.currentTrick, s.current = t, p
			break
		}
	}
	s.shownAt = now
}

// Current is the problem being asked.
func (s *Session) Current() trick.Problem { return s.current }

// CurrentTrick is the trick the current problem was made for.
func (s *Session) CurrentTrick() trick.Trick { return s.currentTrick }

// Elapsed is how long the current problem has been shown.
func (s *Session) Elapsed(now time.Time) time.Duration { return now.Sub(s.shownAt) }

// Submit records an answer and moves on to the next problem.
func (s *Session) Submit(answer int, now time.Time) Result {
	r := Result{
		Trick:   s.currentTrick,
		Problem: s.current,
		Given:   answer,
		Correct: answer == s.current.Answer,
		Took:    now.Sub(s.shownAt),
	}
	s.results = append(s.results, r)
	if r.Correct {
		s.streak++
		s.best = max(s.best, s.streak)
	} else {
		s.streak = 0
	}
	if !s.Done() {
		s.next(now)
	}
	return r
}

// Resume restarts the clock on the current problem, e.g. after the player
// read the explanation of a miss.
func (s *Session) Resume(now time.Time) { s.shownAt = now }

func (s *Session) Done() bool        { return len(s.results) >= s.Total }
func (s *Session) Answered() int     { return len(s.results) }
func (s *Session) Streak() int       { return s.streak }
func (s *Session) BestStreak() int   { return s.best }
func (s *Session) Results() []Result { return s.results }

// Correct is the number of right answers.
func (s *Session) Correct() int {
	n := 0
	for _, r := range s.results {
		if r.Correct {
			n++
		}
	}
	return n
}

// AvgTime is the average time of correct answers.
func (s *Session) AvgTime() time.Duration {
	var sum time.Duration
	n := 0
	for _, r := range s.results {
		if r.Correct {
			sum += r.Took
			n++
		}
	}
	if n == 0 {
		return 0
	}
	return sum / time.Duration(n)
}

// Slowest returns the slowest answer, right or wrong.
func (s *Session) Slowest() (Result, bool) {
	var slowest Result
	for _, r := range s.results {
		if r.Took > slowest.Took {
			slowest = r
		}
	}
	return slowest, len(s.results) > 0
}

// TrickScore is how one trick went during a session.
type TrickScore struct {
	Trick   trick.Trick
	Correct int
	Total   int
}

// ByTrick sums results per trick, in order of first appearance.
func (s *Session) ByTrick() []TrickScore {
	var scores []TrickScore
	index := map[string]int{}
	for _, r := range s.results {
		i, ok := index[r.Trick.ID()]
		if !ok {
			i = len(scores)
			index[r.Trick.ID()] = i
			scores = append(scores, TrickScore{Trick: r.Trick})
		}
		scores[i].Total++
		if r.Correct {
			scores[i].Correct++
		}
	}
	return scores
}
