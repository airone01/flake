package ft42

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"testing"
)

func TestNoCredentials(t *testing.T) {
	c := New("", "", WithRateLimit(1000))
	if c.HasCredentials() {
		t.Fatal("HasCredentials true with empty creds")
	}
	// A request without credentials fails fast, before any network call.
	if _, err := c.ActiveSessions(context.Background(), 1); !errors.Is(err, ErrNoCredentials) {
		t.Fatalf("ActiveSessions err = %v, want ErrNoCredentials", err)
	}

	c.SetCredentials("u-id", "secret")
	if !c.HasCredentials() {
		t.Fatal("HasCredentials false after SetCredentials")
	}
	if c.ClientID() != "u-id" {
		t.Fatalf("ClientID = %q, want u-id", c.ClientID())
	}

	// A blank id keeps the previous one; the secret is still replaced.
	c.SetCredentials("", "secret2")
	if c.ClientID() != "u-id" {
		t.Fatalf("ClientID after blank-id update = %q, want u-id", c.ClientID())
	}
}

// TestCampusesPagesPastCap guards the bug where the client stopped at the first
// short page. The server here caps the page at 30 even though we ask for 100,
// so a correct client must keep paging until an empty page to see all 75.
func TestCampusesPagesPastCap(t *testing.T) {
	const total, pageCap = 75, 30

	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth/token" {
			io.WriteString(w, `{"access_token":"t","expires_in":7200}`)
			return
		}
		page, _ := strconv.Atoi(r.URL.Query().Get("page"))
		if page < 1 {
			page = 1
		}
		start := (page - 1) * pageCap
		w.Header().Set("Content-Type", "application/json")
		if start >= total {
			io.WriteString(w, "[]")
			return
		}
		end := start + pageCap
		if end > total {
			end = total
		}
		var b strings.Builder
		b.WriteByte('[')
		for i := start; i < end; i++ {
			if i > start {
				b.WriteByte(',')
			}
			fmt.Fprintf(&b, `{"id":%d,"name":"c%d","time_zone":"UTC"}`, i+1, i+1)
		}
		b.WriteByte(']')
		io.WriteString(w, b.String())
	}))
	defer srv.Close()

	c := New("id", "sec", WithBaseURL(srv.URL), WithRateLimit(1000))
	got, err := c.Campuses(context.Background())
	if err != nil {
		t.Fatalf("Campuses: %v", err)
	}
	if len(got) != total {
		t.Fatalf("got %d campuses, want %d (pagination truncated at the page cap?)", len(got), total)
	}
}
