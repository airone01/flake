package trick

import (
	"fmt"
	"math/rand/v2"
)

// diffSquares: (m − d)(m + d) = m² − d², for two numbers equally far
// from an easy-to-square middle.
type diffSquares struct{}

func (diffSquares) ID() string   { return "diffsquares" }
func (diffSquares) Name() string { return "Numbers either side of a round one" }

func (diffSquares) Explain() string {
	return `When two numbers are equally far from a middle number, square the
middle and take away the square of the distance.

  47 × 53  →  both 3 away from 50  →  50² − 3²  =  2500 − 9  =  2491

Level 2 uses middles ending in 5: square them with the "ending in 5" trick.`
}

func (diffSquares) Generate(r *rand.Rand, level int) Problem {
	m := 10 * between(r, 2, 9)
	d := between(r, 1, 4)
	if level >= 2 {
		m = 10*between(r, 1, 9) + 5
		d = between(r, 1, 4)
	}
	a, b := m-d, m+d
	if r.IntN(2) == 0 {
		a, b = b, a
	}
	return Problem{
		Prompt: fmt.Sprintf("%d × %d", a, b),
		Answer: a * b,
		Steps: []string{
			fmt.Sprintf("Both are %d away from %d", d, m),
			fmt.Sprintf("%d² = %d, %d² = %d", m, m*m, d, d*d),
			fmt.Sprintf("%d − %d → %d", m*m, d*d, a*b),
		},
	}
}

// near100: write a = 100 + x and b = 100 + y; then
// a × b = (a + y) × 100 + x × y.
type near100 struct{}

func (near100) ID() string   { return "near100" }
func (near100) Name() string { return "Multiply numbers near 100" }

func (near100) Explain() string {
	return `Write how far each number is from 100. Cross-add one number with the
other's distance, then add the product of the distances.

  97 × 96   distances −3 and −4
            97 − 4 = 93  →  9300
            (−3) × (−4) = 12   →  9312

Level 2 mixes numbers above and below 100, where the distances' product
can be negative:

  103 × 98  →  103 − 2 = 101  →  10100,  3 × (−2) = −6  →  10094`
}

func (near100) Generate(r *rand.Rand, level int) Problem {
	pick := func() int {
		if level >= 2 {
			// 88..112, but never 100 itself
			x := between(r, 1, 12)
			if r.IntN(2) == 0 {
				x = -x
			}
			return 100 + x
		}
		return between(r, 88, 99)
	}
	a, b := pick(), pick()
	x, y := a-100, b-100
	cross := a + y
	return Problem{
		Prompt: fmt.Sprintf("%d × %d", a, b),
		Answer: a * b,
		Steps: []string{
			fmt.Sprintf("Distances from 100: %s and %s", signed(x), signed(y)),
			fmt.Sprintf("Cross: %d %s %d = %d → %d", a, sign(y), abs(y), cross, cross*100),
			fmt.Sprintf("Distances multiplied: (%s) × (%s) = %s", signed(x), signed(y), signed(x*y)),
			fmt.Sprintf("%d %s %d → %d", cross*100, sign(x*y), abs(x*y), a*b),
		},
	}
}

// signed formats n with an explicit sign, using a real minus.
func signed(n int) string { return sign(n) + fmt.Sprint(abs(n)) }

func sign(n int) string {
	if n < 0 {
		return "−"
	}
	return "+"
}

func abs(n int) int {
	if n < 0 {
		return -n
	}
	return n
}
