package trick

import (
	"fmt"
	"math/rand/v2"
)

// times5: × 5 is × 10 then halved (or halved first, when even).
type times5 struct{}

func (times5) ID() string   { return "times5" }
func (times5) Name() string { return "Multiply by 5" }

func (times5) Explain() string {
	return `Multiplying by 5 is multiplying by 10, then halving.

  68 × 5  →  68 ÷ 2 = 34  →  340      (even: halve first)
  47 × 5  →  470  →  470 ÷ 2 = 235    (odd: add the 0 first)`
}

func (times5) Generate(r *rand.Rand, level int) Problem {
	n := between(r, 12, 99)
	if level >= 2 {
		n = between(r, 102, 999)
	}
	steps := []string{
		fmt.Sprintf("%d × 10 = %d", n, n*10),
		fmt.Sprintf("%d ÷ 2 → %d", n*10, n*5),
	}
	if n%2 == 0 {
		steps = []string{
			fmt.Sprintf("Even, so halve first: %d ÷ 2 = %d", n, n/2),
			fmt.Sprintf("%d × 10 → %d", n/2, n*5),
		}
	}
	return Problem{Prompt: fmt.Sprintf("%d × 5", n), Answer: n * 5, Steps: steps}
}

// div5: ÷ 5 is × 2 then ÷ 10.
type div5 struct{}

func (div5) ID() string   { return "div5" }
func (div5) Name() string { return "Divide by 5" }

func (div5) Explain() string {
	return `Dividing by 5 is doubling, then dividing by 10.

  135 ÷ 5  →  135 × 2 = 270  →  27`
}

func (div5) Generate(r *rand.Rand, level int) Problem {
	k := between(r, 3, 40)
	if level >= 2 {
		k = between(r, 41, 400)
	}
	n := 5 * k
	return Problem{
		Prompt: fmt.Sprintf("%d ÷ 5", n),
		Answer: k,
		Steps: []string{
			fmt.Sprintf("Double: %d × 2 = %d", n, 2*n),
			fmt.Sprintf("Drop the 0 → %d", k),
		},
	}
}

// times25: × 25 is × 100 then ÷ 4.
type times25 struct{}

func (times25) ID() string   { return "times25" }
func (times25) Name() string { return "Multiply by 25" }

func (times25) Explain() string {
	return `Multiplying by 25 is multiplying by 100, then dividing by 4.

  36 × 25  →  36 ÷ 4 = 9  →  900          (multiple of 4: divide first)
  27 × 25  →  2700  →  1350  →  675       (otherwise halve twice)`
}

func (times25) Generate(r *rand.Rand, level int) Problem {
	var n int
	var steps []string
	if level >= 2 {
		n = between(r, 13, 199)
		steps = []string{
			fmt.Sprintf("%d × 100 = %d", n, n*100),
			fmt.Sprintf("Halve: %d", n*50),
			fmt.Sprintf("Halve again → %d", n*25),
		}
	} else {
		n = 4 * between(r, 2, 24)
		steps = []string{
			fmt.Sprintf("Multiple of 4, so divide first: %d ÷ 4 = %d", n, n/4),
			fmt.Sprintf("%d × 100 → %d", n/4, n*25),
		}
	}
	return Problem{Prompt: fmt.Sprintf("%d × 25", n), Answer: n * 25, Steps: steps}
}

// div25: ÷ 25 is × 4 then ÷ 100.
type div25 struct{}

func (div25) ID() string   { return "div25" }
func (div25) Name() string { return "Divide by 25" }

func (div25) Explain() string {
	return `Dividing by 25 is multiplying by 4, then dividing by 100.

  875 ÷ 25  →  875 × 4 = 3500  →  35`
}

func (div25) Generate(r *rand.Rand, level int) Problem {
	k := between(r, 3, 40)
	if level >= 2 {
		k = between(r, 41, 400)
	}
	n := 25 * k
	return Problem{
		Prompt: fmt.Sprintf("%d ÷ 25", n),
		Answer: k,
		Steps: []string{
			fmt.Sprintf("%d × 4 = %d (double twice)", n, 4*n),
			fmt.Sprintf("Drop the two 0s → %d", k),
		},
	}
}
