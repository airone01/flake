package trick

import (
	"fmt"
	"math/rand/v2"
	"strings"
)

// times11: keep the outer digits, and put the sum of each pair of
// neighbouring digits in between, carrying from the right.
type times11 struct{}

func (times11) ID() string   { return "times11" }
func (times11) Name() string { return "Multiply by 11" }

func (times11) Explain() string {
	return `Keep the first and last digits, and write the sum of each pair of
neighbouring digits in between.

  43 × 11  →  4 _ 3  →  4 (4+3) 3  =  473

If a sum is 10 or more, keep its last digit and carry 1 to the left:

  78 × 11  →  7 (7+8) 8  →  7 15 8  →  (7+1) 5 8  =  858`
}

func (times11) Generate(r *rand.Rand, level int) Problem {
	n := between(r, 12, 99)
	if level >= 2 {
		n = between(r, 102, 999)
	}
	return Problem{
		Prompt: fmt.Sprintf("%d × 11", n),
		Answer: n * 11,
		Steps:  times11Steps(n),
	}
}

func times11Steps(n int) []string {
	ds := digits(n)
	sums := make([]string, 0, len(ds)-1)
	// raw: outer digits with the neighbour sums in between, before carrying
	raw := []string{fmt.Sprint(ds[0])}
	carries := false
	for i := 0; i+1 < len(ds); i++ {
		s := ds[i] + ds[i+1]
		carries = carries || s >= 10
		sums = append(sums, fmt.Sprintf("%d+%d=%d", ds[i], ds[i+1], s))
		raw = append(raw, fmt.Sprint(s))
	}
	raw = append(raw, fmt.Sprint(ds[len(ds)-1]))

	// one blank per neighbour pair
	blanks := strings.TrimSpace(strings.Repeat("_ ", len(ds)-1))
	outer := fmt.Sprintf("%d %s %d", ds[0], blanks, ds[len(ds)-1])
	steps := []string{
		"Keep the outer digits: " + outer,
		"Sums of neighbours: " + strings.Join(sums, ", "),
	}
	if carries {
		steps = append(steps,
			"Before carrying: "+strings.Join(raw, " | "),
			"From the right, keep one digit per slot and carry the rest left")
	}
	return append(steps, fmt.Sprintf("→ %d", n*11))
}
