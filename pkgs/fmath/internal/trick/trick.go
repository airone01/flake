// Package trick defines the mental math rules fmath trains, and generates
// problems that each rule applies to.
package trick

import "math/rand/v2"

// Problem is one question, with the trick worked out on it.
type Problem struct {
	Prompt string
	Answer int
	// Steps applies the trick to this exact problem, shown after a miss
	Steps []string
}

// Trick is a mental math rule.
type Trick interface {
	ID() string
	Name() string
	// Explain describes the rule, with a worked example.
	Explain() string
	// Generate returns a problem the rule applies to. Higher levels are harder.
	Generate(r *rand.Rand, level int) Problem
}

// MaxLevel is the highest difficulty every trick supports.
const MaxLevel = 2

// registry lists every trick, in menu order. Add new tricks here.
var registry = []Trick{
	times5{},
	div5{},
	doubling{},
	times9{},
	times11{},
	times99{},
	times25{},
	div25{},
	complement{},
	percentSwap{},
	square5{},
	sameTens{},
	square50{},
	diffSquares{},
	squareRound{},
	near100{},
}

// All returns every trick, in menu order.
func All() []Trick { return registry }

// ByID finds a trick, or returns nil.
func ByID(id string) Trick {
	for _, t := range registry {
		if t.ID() == id {
			return t
		}
	}
	return nil
}

func digits(n int) []int {
	if n == 0 {
		return []int{0}
	}
	var ds []int
	for ; n > 0; n /= 10 {
		ds = append([]int{n % 10}, ds...)
	}
	return ds
}

// between returns a random int in [lo, hi].
func between(r *rand.Rand, lo, hi int) int { return lo + r.IntN(hi-lo+1) }
