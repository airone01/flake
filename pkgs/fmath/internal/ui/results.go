package ui

import (
	"fmt"
	"strings"

	tea "charm.land/bubbletea/v2"

	"fmath/internal/session"
	"fmath/internal/trick"
)

type resultsModel struct {
	sess *session.Session
	// trick is what to retry, nil for the mixed drill
	trick   trick.Trick
	saveErr error
}

func (m resultsModel) update(msg tea.Msg) (resultsModel, tea.Cmd) {
	key, ok := msg.(tea.KeyPressMsg)
	if !ok {
		return m, nil
	}
	switch key.String() {
	case "enter", "esc", "q":
		return m, send(toMenuMsg{})
	case "r":
		return m, send(startDrillMsg{trick: m.trick, level: m.sess.Level})
	}
	return m, nil
}

func (m resultsModel) view() string {
	s := m.sess
	var b strings.Builder
	b.WriteString(titleStyle.Render("Results · " + s.Name))
	b.WriteString("\n")

	score := fmt.Sprintf("%d/%d correct", s.Correct(), s.Total)
	if s.Correct() == s.Total {
		b.WriteString(goodStyle.Render(score))
	} else {
		b.WriteString(badStyle.Render(score))
	}
	b.WriteString("\n")
	fmt.Fprintf(&b, "average time  %s\n", seconds(s.AvgTime()))
	fmt.Fprintf(&b, "best streak   %d\n", s.BestStreak())
	if slow, ok := s.Slowest(); ok {
		fmt.Fprintf(&b, "slowest       %s (%s)\n", slow.Problem.Prompt, seconds(slow.Took))
	}

	if m.trick == nil {
		b.WriteString("\n")
		for _, ts := range s.ByTrick() {
			score := fmt.Sprintf("%d/%d", ts.Correct, ts.Total)
			if ts.Correct < ts.Total {
				score = badStyle.Render(score)
			}
			fmt.Fprintf(&b, "  %-40s %s\n", ts.Trick.Name(), score)
		}
	}

	if m.saveErr != nil {
		b.WriteString("\n" + badStyle.Render("Couldn't save stats: "+m.saveErr.Error()) + "\n")
	}
	b.WriteString(helpStyle.Render("r retry · enter menu"))
	return b.String()
}
