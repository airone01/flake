package ui

import (
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"

	tea "charm.land/bubbletea/v2"

	"fmath/internal/stats"
	"fmath/internal/trick"
)

// driver feeds messages to the App and runs the commands they return,
// dropping slow ones (timer ticks) so tests don't wait on the clock.
type driver struct {
	t   *testing.T
	app App
}

func (d *driver) send(msg tea.Msg) {
	d.t.Helper()
	model, cmd := d.app.Update(msg)
	d.app = model.(App)
	d.run(cmd)
}

func (d *driver) run(cmd tea.Cmd) {
	if cmd == nil {
		return
	}
	out := make(chan tea.Msg, 1)
	go func() { out <- cmd() }()
	select {
	case msg := <-out:
		switch msg := msg.(type) {
		case nil:
		case tea.BatchMsg:
			for _, c := range msg {
				d.run(c)
			}
		case tea.QuitMsg:
		default:
			d.send(msg)
		}
	case <-time.After(20 * time.Millisecond):
	}
}

func (d *driver) key(s string) {
	d.t.Helper()
	switch s {
	case "enter":
		d.send(tea.KeyPressMsg{Code: tea.KeyEnter})
	case "esc":
		d.send(tea.KeyPressMsg{Code: tea.KeyEscape})
	case "down":
		d.send(tea.KeyPressMsg{Code: tea.KeyDown})
	default:
		for _, r := range s {
			d.send(tea.KeyPressMsg{Code: r, Text: string(r)})
		}
	}
}

func (d *driver) view() string { return d.app.View().Content }

func TestFullDrill(t *testing.T) {
	path := filepath.Join(t.TempDir(), "stats.json")
	st, _ := stats.Load(path)
	d := &driver{t: t, app: New(st, path)}
	first := trick.All()[0]

	if !strings.Contains(d.view(), first.Name()) {
		t.Fatalf("menu:\n%s", d.view())
	}

	d.key("down")  // skip "Mixed"
	d.key("enter") // open lesson
	if d.app.screen != lessonScreen || d.app.lesson.trick == nil || d.app.lesson.trick.ID() != first.ID() {
		t.Fatalf("lesson:\n%s", d.view())
	}

	d.key("enter") // start level 1
	if d.app.screen != drillScreen {
		t.Fatalf("expected drill, got screen %d", d.app.screen)
	}

	// Letters are ignored by the answer field
	d.key("abc")
	if v := d.app.drill.input.Value(); v != "" {
		t.Fatalf("input accepted letters: %q", v)
	}

	for i := range ProblemsPerDrill {
		answer := d.app.drill.sess.Current().Answer
		if i == 0 {
			// Miss the first one: the explanation shows until enter
			d.key("1")
			d.key("enter")
			if !d.app.drill.reviewing || !strings.Contains(d.view(), "✗") {
				t.Fatalf("expected review after a miss:\n%s", d.view())
			}
			d.key("enter")
			continue
		}
		d.key(strconv.Itoa(answer))
		d.key("enter")
	}

	if d.app.screen != resultsScreen {
		t.Fatalf("expected results, got screen %d:\n%s", d.app.screen, d.view())
	}
	if !strings.Contains(d.view(), "9/10 correct") {
		t.Fatalf("results:\n%s", d.view())
	}
	if d.app.results.saveErr != nil {
		t.Fatal(d.app.results.saveErr)
	}

	saved, err := stats.Load(path)
	if err != nil {
		t.Fatal(err)
	}
	if got := saved.Tricks[first.ID()]; got.Attempts != 10 || got.Correct != 9 {
		t.Fatalf("saved stats: %+v", got)
	}

	d.key("enter") // back to the menu, which now shows the stats
	if d.app.screen != menuScreen || !strings.Contains(d.view(), "90%") {
		t.Fatalf("menu after drill:\n%s", d.view())
	}
}

// answerAll answers every problem of the current drill correctly.
func (d *driver) answerAll() {
	d.t.Helper()
	for d.app.screen == drillScreen {
		d.key(strconv.Itoa(d.app.drill.sess.Current().Answer))
		d.key("enter")
	}
}

func TestMixedDrill(t *testing.T) {
	path := filepath.Join(t.TempDir(), "stats.json")
	st, _ := stats.Load(path)
	d := &driver{t: t, app: New(st, path)}

	d.key("enter") // "Mixed" is the first item
	if d.app.screen != lessonScreen || d.app.lesson.trick != nil {
		t.Fatalf("expected the mixed lesson:\n%s", d.view())
	}
	d.key("enter")
	if !d.app.drill.mixed || !strings.Contains(d.view(), "Mixed · level 1") {
		t.Fatalf("drill:\n%s", d.view())
	}

	// The trick isn't named while asking, only after a miss
	name := d.app.drill.sess.CurrentTrick().Name()
	if strings.Contains(d.view(), name) {
		t.Fatalf("mixed drill reveals the trick:\n%s", d.view())
	}
	d.key("1")
	d.key("enter")
	if !strings.Contains(d.view(), "Trick: ") || !strings.Contains(d.view(), name) {
		t.Fatalf("miss should name the trick:\n%s", d.view())
	}
	d.key("enter")
	d.answerAll()

	if d.app.screen != resultsScreen || !strings.Contains(d.view(), name) {
		t.Fatalf("results should break down by trick:\n%s", d.view())
	}

	// Stats are recorded under each problem's own trick
	saved, _ := stats.Load(path)
	total := 0
	for _, tr := range saved.Tricks {
		total += tr.Attempts
	}
	if total != ProblemsPerDrill || saved.Tricks[d.app.drill.sess.Results()[0].Trick.ID()].Attempts == 0 {
		t.Fatalf("saved stats: %+v", saved.Tricks)
	}

	// Retrying stays in mixed mode
	d.key("r")
	if d.app.screen != drillScreen || !d.app.drill.mixed {
		t.Fatalf("retry left mixed mode")
	}
}
