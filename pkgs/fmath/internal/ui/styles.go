package ui

import (
	"fmt"
	"time"

	"charm.land/lipgloss/v2"
)

var (
	purple = lipgloss.Color("#a78bfa")
	green  = lipgloss.Color("#4ade80")
	red    = lipgloss.Color("#f87171")
	gray   = lipgloss.Color("#8b8b9a")

	titleStyle   = lipgloss.NewStyle().Bold(true).Foreground(purple).MarginBottom(1)
	subtleStyle  = lipgloss.NewStyle().Foreground(gray)
	goodStyle    = lipgloss.NewStyle().Foreground(green).Bold(true)
	badStyle     = lipgloss.NewStyle().Foreground(red).Bold(true)
	promptStyle  = lipgloss.NewStyle().Bold(true).Padding(1, 4).Border(lipgloss.RoundedBorder()).BorderForeground(purple)
	selectedItem = lipgloss.NewStyle().Foreground(purple).Bold(true)
	helpStyle    = subtleStyle.MarginTop(1)
)

func seconds(d time.Duration) string { return fmt.Sprintf("%.1fs", d.Seconds()) }
