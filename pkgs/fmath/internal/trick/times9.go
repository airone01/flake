package trick

import (
	"fmt"
	"math/rand/v2"
)

// times9: n × 9 = n × 10 − n.
type times9 struct{}

func (times9) ID() string   { return "times9" }
func (times9) Name() string { return "Multiply by 9" }

func (times9) Explain() string {
	return `Multiplying by 9 is multiplying by 10, then taking the number away once.

  74 × 9  →  740 − 74  =  666`
}

func (times9) Generate(r *rand.Rand, level int) Problem {
	n := between(r, 12, 99)
	if level >= 2 {
		n = between(r, 102, 999)
	}
	return Problem{
		Prompt: fmt.Sprintf("%d × 9", n),
		Answer: n * 9,
		Steps: []string{
			fmt.Sprintf("%d × 10 = %d", n, n*10),
			fmt.Sprintf("%d − %d → %d", n*10, n, n*9),
		},
	}
}
