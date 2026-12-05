package ui

import (
	"fmt"
	"strings"

	tea "charm.land/bubbletea/v2"

	"fmath/internal/stats"
	"fmath/internal/trick"
)

type menuModel struct {
	tricks []trick.Trick
	stats  *stats.Stats
	cursor int
}

func newMenu(st *stats.Stats) menuModel {
	return menuModel{tricks: trick.All(), stats: st}
}

func (m menuModel) update(msg tea.Msg) (menuModel, tea.Cmd) {
	key, ok := msg.(tea.KeyPressMsg)
	if !ok {
		return m, nil
	}
	// item 0 is the mixed drill, then one per trick
	items := len(m.tricks) + 1
	switch key.String() {
	case "up", "k":
		m.cursor = (m.cursor - 1 + items) % items
	case "down", "j":
		m.cursor = (m.cursor + 1) % items
	case "enter", "space":
		if m.cursor == 0 {
			return m, send(openLessonMsg{})
		}
		return m, send(openLessonMsg{trick: m.tricks[m.cursor-1]})
	case "q", "esc":
		return m, tea.Quit
	}
	return m, nil
}

func (m menuModel) view() string {
	var b strings.Builder
	b.WriteString(titleStyle.Render("fmath · fast mental math"))
	b.WriteString("\n")

	item := func(i int, name string) {
		if i == m.cursor {
			b.WriteString(selectedItem.Render("› " + name))
		} else {
			b.WriteString("  " + name)
		}
	}

	item(0, mixedName)
	b.WriteString(subtleStyle.Render("   all tricks, weak spots first"))
	b.WriteString("\n\n")

	for i, t := range m.tricks {
		item(i+1, t.Name())
		if st, ok := m.stats.Tricks[t.ID()]; ok && st.Attempts > 0 {
			b.WriteString(subtleStyle.Render(fmt.Sprintf("   %3.0f%% · %s avg",
				st.Accuracy()*100, seconds(st.AvgTime()))))
		}
		b.WriteString("\n")
	}

	b.WriteString(helpStyle.Render("↑/↓ choose · enter open · q quit"))
	return b.String()
}
