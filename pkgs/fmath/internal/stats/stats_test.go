package stats

import (
	"math/rand/v2"
	"path/filepath"
	"testing"
	"time"

	"fmath/internal/session"
	"fmath/internal/trick"
)

func TestRoundTrip(t *testing.T) {
	path := filepath.Join(t.TempDir(), "sub", "stats.json")

	s, err := Load(path)
	if err != nil || len(s.Tricks) != 0 {
		t.Fatalf("missing file should load empty: %v %v", s, err)
	}

	now := time.Unix(0, 0)
	sess := session.New("test", session.Single{Trick: trick.ByID("times11")}, 1, 2, rand.New(rand.NewPCG(1, 2)), now)
	sess.Submit(sess.Current().Answer, now.Add(3*time.Second))
	sess.Submit(-1, now.Add(4*time.Second))
	s.Record(sess)
	if err := s.Save(path); err != nil {
		t.Fatal(err)
	}

	got, err := Load(path)
	if err != nil {
		t.Fatal(err)
	}
	tr := got.Tricks["times11"]
	if tr.Attempts != 2 || tr.Correct != 1 || tr.AvgTime() != 3*time.Second || tr.Accuracy() != 0.5 {
		t.Fatalf("got %+v", tr)
	}
}

func TestWeakSpots(t *testing.T) {
	st := &Stats{Tricks: map[string]Trick{
		// solid: 95% in 2s
		"times5": {Attempts: 100, Correct: 95, CorrectMs: 95 * 2000},
		// weak: 50% in 8s
		"times9": {Attempts: 100, Correct: 50, CorrectMs: 50 * 8000},
	}}
	if strong, weak := st.Weight("times5"), st.Weight("times9"); weak <= 2*strong {
		t.Fatalf("weak trick should weigh much more: %v vs %v", weak, strong)
	}
	if st.Weight("never-tried") <= st.Weight("times5") {
		t.Fatal("untried tricks should come up more than solid ones")
	}

	w := WeakSpots{Stats: st, Tricks: []trick.Trick{trick.ByID("times5"), trick.ByID("times9")}}
	r := rand.New(rand.NewPCG(1, 2))
	counts := map[string]int{}
	for range 10000 {
		counts[w.Pick(r).ID()]++
	}
	if counts["times9"] < 2*counts["times5"] {
		t.Fatalf("picks: %v", counts)
	}
}
