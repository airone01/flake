package ui

import (
	"fmt"

	tea "charm.land/bubbletea/v2"

	"fmath/internal/trick"
)

const mixedName = "Mixed"

const mixedExplain = `Problems from every trick, without saying which one fits:
spotting the right trick is half the skill.

Tricks you get wrong or answer slowly come up more often, and
tricks you haven't tried much come up a lot at first.`

// lessonModel explains a trick before drilling it. A nil trick is the
// mixed drill.
type lessonModel struct {
	trick trick.Trick
}

func (m lessonModel) update(msg tea.Msg) (lessonModel, tea.Cmd) {
	key, ok := msg.(tea.KeyPressMsg)
	if !ok {
		return m, nil
	}
	switch s := key.String(); s {
	case "enter", "1":
		return m, send(startDrillMsg{trick: m.trick, level: 1})
	case "esc", "q":
		return m, send(toMenuMsg{})
	default:
		if len(s) == 1 && s[0] >= '2' && int(s[0]-'0') <= trick.MaxLevel {
			return m, send(startDrillMsg{trick: m.trick, level: int(s[0] - '0')})
		}
	}
	return m, nil
}

func (m lessonModel) view() string {
	name, explain := mixedName, mixedExplain
	if m.trick != nil {
		name, explain = m.trick.Name(), m.trick.Explain()
	}
	return titleStyle.Render(name) + "\n" +
		explain + "\n" +
		helpStyle.Render(fmt.Sprintf("enter start · 1-%d pick a level · esc back", trick.MaxLevel))
}
