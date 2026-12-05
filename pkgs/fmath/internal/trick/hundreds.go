package trick

import (
	"fmt"
	"math/rand/v2"
	"strings"
)

// times99: × 99 is × 100 minus the number, × 101 is × 100 plus it.
type times99 struct{}

func (times99) ID() string   { return "times99" }
func (times99) Name() string { return "Multiply by 99 or 101" }

func (times99) Explain() string {
	return `Multiply by 100, then take the number away (× 99) or add it (× 101).

  67 × 99   →  6700 − 67  =  6633
  67 × 101  →  6700 + 67  =  6767`
}

func (times99) Generate(r *rand.Rand, level int) Problem {
	n := between(r, 12, 99)
	m := 99
	if level >= 2 {
		n = between(r, 102, 999)
		if r.IntN(2) == 0 {
			m = 101
		}
	}
	op := "−"
	if m == 101 {
		op = "+"
	}
	return Problem{
		Prompt: fmt.Sprintf("%d × %d", n, m),
		Answer: n * m,
		Steps: []string{
			fmt.Sprintf("%d × 100 = %d", n, n*100),
			fmt.Sprintf("%d %s %d → %d", n*100, op, n, n*m),
		},
	}
}

// complement: 1000 − n is "all digits from 9, the last from 10".
type complement struct{}

func (complement) ID() string   { return "complement" }
func (complement) Name() string { return "Subtract from 1000" }

func (complement) Explain() string {
	return `To take a number away from 1000 (or 10000), take every digit
from 9, except the last one, which you take from 10.

  1000 − 347  →  9−3, 9−4, 10−7  →  653

Level 2 subtracts four-digit numbers from 10000.`
}

func (complement) Generate(r *rand.Rand, level int) Problem {
	base, lo, hi := 1000, 101, 999
	if level >= 2 {
		base, lo, hi = 10000, 1001, 9999
	}
	n := between(r, lo, hi)
	// The rule is about the last non-zero digit: keep it simple
	for n%10 == 0 {
		n = between(r, lo, hi)
	}

	ds := digits(n)
	parts := make([]string, len(ds))
	for i, d := range ds {
		from := 9
		if i == len(ds)-1 {
			from = 10
		}
		parts[i] = fmt.Sprintf("%d−%d=%d", from, d, from-d)
	}
	return Problem{
		Prompt: fmt.Sprintf("%d − %d", base, n),
		Answer: base - n,
		Steps: []string{
			"Every digit from 9, the last from 10",
			strings.Join(parts, ", "),
			fmt.Sprintf("→ %d", base-n),
		},
	}
}
