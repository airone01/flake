package trick

import (
	"fmt"
	"math/rand/v2"
)

// doubling: × 4 is doubling twice, × 8 three times.
type doubling struct{}

func (doubling) ID() string   { return "doubling" }
func (doubling) Name() string { return "Multiply by 4 or 8" }

func (doubling) Explain() string {
	return `Multiplying by 4 is doubling twice. Multiplying by 8 is doubling three times.

  37 × 4  →  74  →  148
  37 × 8  →  74  →  148  →  296

Level 1 multiplies by 4, level 2 by 8.`
}

func (doubling) Generate(r *rand.Rand, level int) Problem {
	n := between(r, 13, 99)
	times := 2
	if level >= 2 {
		n = between(r, 13, 199)
		times = 3
	}
	steps := make([]string, 0, times)
	v := n
	for i := range times {
		prefix := "Double"
		if i > 0 {
			prefix = "Double again"
		}
		steps = append(steps, fmt.Sprintf("%s: %d → %d", prefix, v, 2*v))
		v *= 2
	}
	return Problem{Prompt: fmt.Sprintf("%d × %d", n, 1<<times), Answer: v, Steps: steps}
}
