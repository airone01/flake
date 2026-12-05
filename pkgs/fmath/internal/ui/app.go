// Package ui is the Bubble Tea front end. The root App owns one model per
// screen and switches between them on navigation messages.
package ui

import (
	"math/rand/v2"
	"time"

	tea "charm.land/bubbletea/v2"
	"charm.land/lipgloss/v2"

	"fmath/internal/session"
	"fmath/internal/stats"
	"fmath/internal/trick"
)

// ProblemsPerDrill is how many problems one drill asks.
const ProblemsPerDrill = 10

type screen int

const (
	menuScreen screen = iota
	lessonScreen
	drillScreen
	resultsScreen
)

// Navigation messages, sent by screens to the App.
type (
	toMenuMsg struct{}
	// trick is nil for the mixed drill
	openLessonMsg struct{ trick trick.Trick }
	startDrillMsg struct {
		trick trick.Trick
		level int
	}
	drillDoneMsg struct{ sess *session.Session }
	savedMsg     struct{ err error }
)

func send(msg tea.Msg) tea.Cmd { return func() tea.Msg { return msg } }

type App struct {
	screen  screen
	menu    menuModel
	lesson  lessonModel
	drill   drillModel
	results resultsModel

	// drilling is the trick of the current drill, nil when mixed
	drilling trick.Trick

	stats     *stats.Stats
	statsPath string
	rng       *rand.Rand
	width     int
	height    int
}

func New(st *stats.Stats, statsPath string) App {
	return App{
		menu:      newMenu(st),
		stats:     st,
		statsPath: statsPath,
		rng:       rand.New(rand.NewPCG(uint64(time.Now().UnixNano()), 0)),
	}
}

func (a App) Init() tea.Cmd { return nil }

func (a App) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	switch msg := msg.(type) {
	case tea.KeyPressMsg:
		if msg.String() == "ctrl+c" {
			return a, tea.Quit
		}
	case tea.WindowSizeMsg:
		a.width, a.height = msg.Width, msg.Height
		return a, nil

	case toMenuMsg:
		a.screen = menuScreen
		a.menu = newMenu(a.stats)
		return a, nil
	case openLessonMsg:
		a.screen = lessonScreen
		a.lesson = lessonModel{trick: msg.trick}
		return a, nil
	case startDrillMsg:
		a.screen = drillScreen
		a.drilling = msg.trick
		var cmd tea.Cmd
		a.drill, cmd = newDrill(a.newSession(msg.trick, msg.level), msg.trick == nil)
		return a, cmd
	case drillDoneMsg:
		a.screen = resultsScreen
		a.results = resultsModel{sess: msg.sess, trick: a.drilling}
		a.stats.Record(msg.sess)
		return a, a.save()
	case savedMsg:
		a.results.saveErr = msg.err
		return a, nil
	}

	var cmd tea.Cmd
	switch a.screen {
	case menuScreen:
		a.menu, cmd = a.menu.update(msg)
	case lessonScreen:
		a.lesson, cmd = a.lesson.update(msg)
	case drillScreen:
		a.drill, cmd = a.drill.update(msg)
	case resultsScreen:
		a.results, cmd = a.results.update(msg)
	}
	return a, cmd
}

// newSession drills one trick, or every trick weighted towards weak spots
// when t is nil.
func (a App) newSession(t trick.Trick, level int) *session.Session {
	if t == nil {
		picker := stats.WeakSpots{Stats: a.stats, Tricks: trick.All()}
		return session.New(mixedName, picker, level, ProblemsPerDrill, a.rng, time.Now())
	}
	return session.New(t.Name(), session.Single{Trick: t}, level, ProblemsPerDrill, a.rng, time.Now())
}

// save writes stats in the background, so the UI never waits on the disk.
func (a App) save() tea.Cmd {
	st, path := a.stats, a.statsPath
	return func() tea.Msg { return savedMsg{err: st.Save(path)} }
}

func (a App) View() tea.View {
	var content string
	switch a.screen {
	case menuScreen:
		content = a.menu.view()
	case lessonScreen:
		content = a.lesson.view()
	case drillScreen:
		content = a.drill.view()
	case resultsScreen:
		content = a.results.view()
	}
	if a.width > 0 && a.height > 0 {
		content = lipgloss.Place(a.width, a.height, lipgloss.Center, lipgloss.Center, content)
	}
	v := tea.NewView(content)
	v.AltScreen = true
	return v
}
