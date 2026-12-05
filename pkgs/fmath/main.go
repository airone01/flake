// fmath trains fast mental math tricks in the terminal.
package main

import (
	"fmt"
	"os"

	tea "charm.land/bubbletea/v2"

	"fmath/internal/stats"
	"fmath/internal/ui"
)

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, "fmath:", err)
		os.Exit(1)
	}
}

func run() error {
	path, err := stats.Path()
	if err != nil {
		return err
	}
	st, err := stats.Load(path)
	if err != nil {
		return fmt.Errorf("loading stats from %s: %w", path, err)
	}

	_, err = tea.NewProgram(ui.New(st, path)).Run()
	return err
}
