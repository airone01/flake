package trick

import (
	"fmt"
	"math/rand/v2"
)

// sameTens: same tens digit t, units adding to 10:
// (10t + u)(10t + 10 − u) = t(t+1) followed by u(10 − u) on two digits.
type sameTens struct{}

func (sameTens) ID() string   { return "sametens" }
func (sameTens) Name() string { return "Same tens, units adding to 10" }

func (sameTens) Explain() string {
	return `When two numbers share their tens and their units add up to 10,
multiply the tens by the next number up, then write the product of
the units after it, on two digits.

  63 × 67  →  6 × 7 = 42,  3 × 7 = 21  →  4221
  81 × 89  →  8 × 9 = 72,  1 × 9 = 09  →  7209

Squares ending in 5 are the special case where both units are 5.`
}

func (sameTens) Generate(r *rand.Rand, level int) Problem {
	t := between(r, 1, 9)
	if level >= 2 {
		t = between(r, 10, 19)
	}
	u := between(r, 1, 9)
	for u == 5 { // that's the "ending in 5" trick
		u = between(r, 1, 9)
	}
	a, b := 10*t+u, 10*t+10-u
	head, tail := t*(t+1), u*(10-u)
	return Problem{
		Prompt: fmt.Sprintf("%d × %d", a, b),
		Answer: a * b,
		Steps: []string{
			fmt.Sprintf("Same tens (%d), units %d + %d = 10", t, u, 10-u),
			fmt.Sprintf("%d × %d = %d", t, t+1, head),
			fmt.Sprintf("%d × %d = %02d", u, 10-u, tail),
			fmt.Sprintf("Write them together → %d", a*b),
		},
	}
}

// square50: (50 ± d)² = (25 ± d) hundreds + d².
type square50 struct{}

func (square50) ID() string   { return "square50" }
func (square50) Name() string { return "Square numbers near 50" }

func (square50) Explain() string {
	return `For a number d away from 50, add (or subtract) d to 25: that's the
hundreds. Then add d².

  53²  →  25 + 3 = 28  →  2800 + 9   =  2809
  46²  →  25 − 4 = 21  →  2100 + 16  =  2116`
}

func (square50) Generate(r *rand.Rand, level int) Problem {
	d := between(r, 1, 9)
	if level >= 2 {
		d = between(r, 10, 20)
	}
	if r.IntN(2) == 0 {
		d = -d
	}
	n := 50 + d
	hundreds := 25 + d
	side := "above"
	if d < 0 {
		side = "below"
	}
	return Problem{
		Prompt: fmt.Sprintf("%d²", n),
		Answer: n * n,
		Steps: []string{
			fmt.Sprintf("%d is %d %s 50", n, abs(d), side),
			fmt.Sprintf("25 %s %d = %d → %d", sign(d), abs(d), hundreds, hundreds*100),
			fmt.Sprintf("%d² = %d", abs(d), d*d),
			fmt.Sprintf("%d + %d → %d", hundreds*100, d*d, n*n),
		},
	}
}

// squareRound: n² = (n − d)(n + d) + d², with n ± d a round number.
type squareRound struct{}

func (squareRound) ID() string   { return "squareround" }
func (squareRound) Name() string { return "Square any two-digit number" }

func (squareRound) Explain() string {
	return `Move the number to the nearest ten, and the same distance the other
way. Multiply those two, then add the distance squared.

  47²  →  50 × 44 = 2200  →  2200 + 3²  =  2209
  82²  →  80 × 84 = 6720  →  6720 + 2²  =  6724

Level 1 stays within 2 of a ten, level 2 uses any two-digit number.`
}

func (squareRound) Generate(r *rand.Rand, level int) Problem {
	var n int
	for {
		n = between(r, 11, 99)
		d := n % 10
		if d == 0 {
			continue
		}
		if level >= 2 || d <= 2 || d >= 8 {
			break
		}
	}
	round := (n + 5) / 10 * 10
	d := abs(n - round)
	other := 2*n - round
	return Problem{
		Prompt: fmt.Sprintf("%d²", n),
		Answer: n * n,
		Steps: []string{
			fmt.Sprintf("%d is %d from %d, so pair %d with %d", n, d, round, round, other),
			fmt.Sprintf("%d × %d = %d", round, other, round*other),
			fmt.Sprintf("%d + %d² → %d", round*other, d, n*n),
		},
	}
}
