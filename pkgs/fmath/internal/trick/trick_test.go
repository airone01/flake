package trick

import (
	"math/rand/v2"
	"strconv"
	"strings"
	"testing"
)

// Every generated problem must be correct, and its steps must end on the answer.
func TestGenerate(t *testing.T) {
	r := rand.New(rand.NewPCG(1, 2))
	for _, tr := range All() {
		for level := 1; level <= MaxLevel; level++ {
			for range 500 {
				p := tr.Generate(r, level)
				if want := eval(t, p.Prompt); p.Answer != want {
					t.Fatalf("%s: %q answered %d, want %d", tr.ID(), p.Prompt, p.Answer, want)
				}
				last := p.Steps[len(p.Steps)-1]
				if !strings.HasSuffix(last, strconv.Itoa(p.Answer)) {
					t.Fatalf("%s: %q steps end with %q", tr.ID(), p.Prompt, last)
				}
			}
		}
	}
}

// eval computes "a × b" and "a²" prompts independently of the tricks.
func eval(t *testing.T, prompt string) int {
	t.Helper()
	atoi := func(s string) int {
		n, err := strconv.Atoi(strings.TrimSpace(s))
		if err != nil {
			t.Fatalf("bad prompt %q", prompt)
		}
		return n
	}
	if a, b, ok := strings.Cut(prompt, "×"); ok {
		return atoi(a) * atoi(b)
	}
	if a, b, ok := strings.Cut(prompt, "÷"); ok {
		if atoi(a)%atoi(b) != 0 {
			t.Fatalf("%q isn't a whole number", prompt)
		}
		return atoi(a) / atoi(b)
	}
	if a, b, ok := strings.Cut(prompt, "−"); ok {
		return atoi(a) - atoi(b)
	}
	if a, b, ok := strings.Cut(prompt, "% of"); ok {
		if atoi(a)*atoi(b)%100 != 0 {
			t.Fatalf("%q isn't a whole number", prompt)
		}
		return atoi(a) * atoi(b) / 100
	}
	if a, ok := strings.CutSuffix(prompt, "²"); ok {
		return atoi(a) * atoi(a)
	}
	t.Fatalf("unknown prompt %q", prompt)
	return 0
}

func TestTimes11Steps(t *testing.T) {
	got := strings.Join(times11Steps(78), " | ")
	want := "Keep the outer digits: 7 _ 8 | Sums of neighbours: 7+8=15 | Before carrying: 7 | 15 | 8 | From the right, keep one digit per slot and carry the rest left | → 858"
	if got != want {
		t.Fatalf("got  %s\nwant %s", got, want)
	}
	if got := times11Steps(123)[0]; got != "Keep the outer digits: 1 _ _ 3" {
		t.Fatalf("got %q", got)
	}
}

func TestNear100Steps(t *testing.T) {
	r := rand.New(rand.NewPCG(3, 4))
	for range 200 {
		p := near100{}.Generate(r, 2)
		if strings.Contains(p.Prompt, "100 ") || strings.HasSuffix(p.Prompt, " 100") {
			t.Fatalf("100 itself isn't a useful problem: %q", p.Prompt)
		}
	}
	// 103 × 98: cross 101 → 10100, distances 3 × −2 = −6
	got := near100Steps(t, 103, 98)
	want := "10100 − 6 → 10094"
	if got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

// near100Steps finds a generated problem for a × b and returns its last step.
func near100Steps(t *testing.T, a, b int) string {
	t.Helper()
	r := rand.New(rand.NewPCG(5, 6))
	prompt := strconv.Itoa(a) + " × " + strconv.Itoa(b)
	for range 100000 {
		if p := (near100{}).Generate(r, 2); p.Prompt == prompt {
			return p.Steps[len(p.Steps)-1]
		}
	}
	t.Fatalf("never generated %q", prompt)
	return ""
}
