package trick

import (
	"fmt"
	"math/rand/v2"
)

// percentSwap: x% of y = y% of x, and one side is usually easy.
type percentSwap struct{}

func (percentSwap) ID() string   { return "percent" }
func (percentSwap) Name() string { return "Swap percentages" }

func (percentSwap) Explain() string {
	return `x% of y is the same as y% of x. Swap them when the other way is easier.

  36% of 25  =  25% of 36  =  36 ÷ 4  =  9
  18% of 50  =  50% of 18  =  18 ÷ 2  =  9`
}

// easyPercents maps a percentage to how to take it of a number.
var easyPercents = map[int]string{
	5:  "÷ 20",
	10: "÷ 10",
	20: "÷ 5",
	25: "÷ 4",
	40: "÷ 5, then × 2",
	50: "÷ 2",
	75: "÷ 4, then × 3",
}

func (percentSwap) Generate(r *rand.Rand, level int) Problem {
	easy := []int{10, 20, 25, 50}
	if level >= 2 {
		easy = []int{5, 40, 75}
	}
	y := easy[r.IntN(len(easy))]
	// x% of y must be a whole number
	x := between(r, 2, 98)
	for x == y || x*y%100 != 0 {
		x = between(r, 2, 98)
	}
	answer := x * y / 100
	return Problem{
		Prompt: fmt.Sprintf("%d%% of %d", x, y),
		Answer: answer,
		Steps: []string{
			fmt.Sprintf("Swap: %d%% of %d = %d%% of %d", x, y, y, x),
			fmt.Sprintf("%d%% is %s", y, easyPercents[y]),
			fmt.Sprintf("%d %s → %d", x, easyPercents[y], answer),
		},
	}
}
