package ui

import (
	"fmt"
	"strconv"
	"strings"
	"time"

	"charm.land/bubbles/v2/textinput"
	tea "charm.land/bubbletea/v2"

	"fmath/internal/session"
)

// tickMsg refreshes the timer. gen ties it to one drill, so the tick loop
// of an abandoned drill dies instead of running alongside the new one.
type tickMsg struct{ gen int }

var drillGen int

func tick(gen int) tea.Cmd {
	return tea.Tick(100*time.Millisecond, func(time.Time) tea.Msg { return tickMsg{gen: gen} })
}

type drillModel struct {
	sess  *session.Session
	input textinput.Model
	gen   int
	now   time.Time
	// mixed drills hide which trick fits until a miss
	mixed bool

	// last is the previous answer, shown as feedback
	last *session.Result
	// reviewing: a miss is being explained, waiting for enter
	reviewing bool
}

func newDrill(sess *session.Session, mixed bool) (drillModel, tea.Cmd) {
	in := textinput.New()
	in.Prompt = "= "
	in.CharLimit = 9
	drillGen++
	m := drillModel{sess: sess, input: in, gen: drillGen, now: time.Now(), mixed: mixed}
	return m, tea.Batch(m.input.Focus(), tick(m.gen))
}

func (m drillModel) update(msg tea.Msg) (drillModel, tea.Cmd) {
	switch msg := msg.(type) {
	case tickMsg:
		if msg.gen != m.gen {
			return m, nil
		}
		m.now = time.Now()
		return m, tick(m.gen)

	case tea.KeyPressMsg:
		switch msg.String() {
		case "esc":
			return m, send(toMenuMsg{})
		case "enter":
			return m.enter()
		}
		if m.reviewing {
			return m, nil
		}
		// Digits only; editing keys (backspace, arrows...) have no Text
		if msg.Text != "" && strings.Trim(msg.Text, "0123456789") != "" {
			return m, nil
		}
	}

	var cmd tea.Cmd
	m.input, cmd = m.input.Update(msg)
	return m, cmd
}

func (m drillModel) enter() (drillModel, tea.Cmd) {
	now := time.Now()
	if m.reviewing {
		m.reviewing = false
		if m.sess.Done() {
			return m, send(drillDoneMsg{sess: m.sess})
		}
		// Reading the explanation doesn't count towards the next answer
		m.sess.Resume(now)
		return m, nil
	}

	answer, err := strconv.Atoi(m.input.Value())
	if err != nil {
		return m, nil
	}
	r := m.sess.Submit(answer, now)
	m.last = &r
	m.input.Reset()

	if !r.Correct {
		m.reviewing = true
		return m, nil
	}
	if m.sess.Done() {
		return m, send(drillDoneMsg{sess: m.sess})
	}
	return m, nil
}

func (m drillModel) view() string {
	var b strings.Builder
	b.WriteString(titleStyle.Render(fmt.Sprintf("%s · level %d", m.sess.Name, m.sess.Level)))
	b.WriteString("\n")
	b.WriteString(subtleStyle.Render(fmt.Sprintf("problem %d/%d · streak %d",
		min(m.sess.Answered()+1, m.sess.Total), m.sess.Total, m.sess.Streak())))
	b.WriteString("\n\n")

	if m.reviewing {
		r := m.last
		b.WriteString(badStyle.Render(fmt.Sprintf("✗ %s = %d", r.Problem.Prompt, r.Problem.Answer)))
		b.WriteString(subtleStyle.Render(fmt.Sprintf("  (you said %d)", r.Given)))
		b.WriteString("\n\n")
		if m.mixed {
			b.WriteString("Trick: " + selectedItem.Render(r.Trick.Name()) + "\n")
		}
		for _, step := range r.Problem.Steps {
			b.WriteString("  " + step + "\n")
		}
		b.WriteString(helpStyle.Render("enter continue · esc quit"))
		return b.String()
	}

	b.WriteString(promptStyle.Render(m.sess.Current().Prompt))
	b.WriteString("\n")
	b.WriteString(m.input.View())
	b.WriteString("   ")
	b.WriteString(subtleStyle.Render(seconds(m.sess.Elapsed(m.now))))
	b.WriteString("\n\n")

	if m.last != nil && m.last.Correct {
		b.WriteString(goodStyle.Render(fmt.Sprintf("✓ %s = %d in %s",
			m.last.Problem.Prompt, m.last.Problem.Answer, seconds(m.last.Took))))
		if m.mixed {
			b.WriteString(subtleStyle.Render("  · " + m.last.Trick.Name()))
		}
	}
	b.WriteString(helpStyle.Render("\nenter answer · esc quit"))
	return b.String()
}
