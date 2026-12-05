package session

import (
	"math/rand/v2"
	"testing"
	"time"

	"fmath/internal/trick"
)

func TestSession(t *testing.T) {
	start := time.Unix(0, 0)
	s := New("test", Single{trick.ByID("square5")}, 1, 3, rand.New(rand.NewPCG(1, 2)), start)

	// right in 2s, wrong in 5s, right in 1s
	r := s.Submit(s.Current().Answer, start.Add(2*time.Second))
	if !r.Correct || r.Took != 2*time.Second {
		t.Fatalf("first answer: %+v", r)
	}
	s.Submit(-1, start.Add(7*time.Second))
	if s.Streak() != 0 {
		t.Fatalf("streak not reset after a miss")
	}
	s.Submit(s.Current().Answer, start.Add(8*time.Second))

	if !s.Done() || s.Correct() != 2 || s.BestStreak() != 1 {
		t.Fatalf("done=%v correct=%d best=%d", s.Done(), s.Correct(), s.BestStreak())
	}
	// only correct answers count towards the average
	if got := s.AvgTime(); got != 1500*time.Millisecond {
		t.Fatalf("avg = %v", got)
	}
	if slow, _ := s.Slowest(); slow.Took != 5*time.Second || slow.Correct {
		t.Fatalf("slowest = %+v", slow)
	}
}

// cycle picks tricks in turn, to test mixed sessions deterministically.
type cycle struct {
	tricks []trick.Trick
	i      *int
}

func (c cycle) Pick(*rand.Rand) trick.Trick {
	t := c.tricks[*c.i%len(c.tricks)]
	*c.i++
	return t
}

func TestByTrick(t *testing.T) {
	now := time.Unix(0, 0)
	a, b := trick.ByID("times5"), trick.ByID("times9")
	s := New("mixed", cycle{[]trick.Trick{a, b}, new(int)}, 1, 4, rand.New(rand.NewPCG(1, 2)), now)

	for i := range 4 {
		if s.CurrentTrick() != []trick.Trick{a, b}[i%2] {
			t.Fatalf("problem %d from %s", i, s.CurrentTrick().ID())
		}
		answer := s.Current().Answer
		if i == 1 {
			answer = -1 // miss one times9
		}
		s.Submit(answer, now)
	}

	got := s.ByTrick()
	if len(got) != 2 || got[0].Correct != 2 || got[1].Correct != 1 || got[1].Total != 2 {
		t.Fatalf("got %+v", got)
	}
}
