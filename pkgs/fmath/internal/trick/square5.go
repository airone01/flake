package trick

import (
	"fmt"
	"math/rand/v2"
)

// square5: for n = 10a + 5, n² = a(a+1) followed by 25.
type square5 struct{}

func (square5) ID() string   { return "square5" }
func (square5) Name() string { return "Square numbers ending in 5" }

func (square5) Explain() string {
	return `Drop the 5, multiply what's left by the next number up,
then write 25 after it.

  65²  →  6 × 7 = 42  →  4225

It works because (10a + 5)² = 100·a(a+1) + 25.`
}

func (square5) Generate(r *rand.Rand, level int) Problem {
	a := between(r, 1, 9)
	if level >= 2 {
		a = between(r, 10, 19)
	}
	n := 10*a + 5
	return Problem{
		Prompt: fmt.Sprintf("%d²", n),
		Answer: n * n,
		Steps: []string{
			fmt.Sprintf("Drop the 5: %d", a),
			fmt.Sprintf("%d × %d = %d", a, a+1, a*(a+1)),
			fmt.Sprintf("Write 25 after it → %d", n*n),
		},
	}
}
