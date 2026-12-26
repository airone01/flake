// Package ft42 is a small client for the 42 intranet API, using the OAuth2
// client-credentials flow. It covers only what ft_alive needs: listing
// campuses and counting the active login sessions at one.
package ft42

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"
)

// DefaultBaseURL is the public 42 API.
const DefaultBaseURL = "https://api.intra.42.fr"

const maxBody = 1 << 16 // cap error/body reads

// Client talks to the 42 API. It is safe for concurrent use.
type Client struct {
	http    *http.Client
	base    string
	id      string
	secret  string
	limiter *Limiter

	mu     sync.Mutex
	token  string
	expiry time.Time
}

// Option configures a Client.
type Option func(*Client)

// WithBaseURL overrides the API root (used by tests).
func WithBaseURL(u string) Option {
	return func(c *Client) {
		if u != "" {
			c.base = strings.TrimRight(u, "/")
		}
	}
}

// WithHTTPClient supplies a custom *http.Client.
func WithHTTPClient(h *http.Client) Option {
	return func(c *Client) {
		if h != nil {
			c.http = h
		}
	}
}

// WithRateLimit caps outgoing requests to perSec requests per second. The 42
// API allows roughly two per second per application.
func WithRateLimit(perSec float64) Option {
	return func(c *Client) { c.limiter = NewLimiter(perSec) }
}

// New builds a Client for the given OAuth application credentials. Either may be
// empty: the client then has no credentials until SetCredentials is called, and
// requests fail with ErrNoCredentials in the meantime.
func New(id, secret string, opts ...Option) *Client {
	c := &Client{
		http:    &http.Client{Timeout: 30 * time.Second},
		base:    DefaultBaseURL,
		id:      id,
		secret:  secret,
		limiter: NewLimiter(2),
	}
	for _, o := range opts {
		o(c)
	}
	return c
}

// ErrNoCredentials is returned when a request is attempted with no OAuth
// application UID and secret configured.
var ErrNoCredentials = errors.New("42 api: no credentials configured")

// SetCredentials replaces the OAuth credentials and discards any cached access
// token, so the next request authenticates with the new secret. This is how a
// rotated secret is applied at runtime without a restart. A blank id keeps the
// current one; the secret is always replaced. Safe for concurrent use.
func (c *Client) SetCredentials(id, secret string) {
	c.mu.Lock()
	if id != "" {
		c.id = id
	}
	c.secret = secret
	c.token = ""
	c.expiry = time.Time{}
	c.mu.Unlock()
}

// HasCredentials reports whether both an application UID and a secret are set.
func (c *Client) HasCredentials() bool {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.id != "" && c.secret != ""
}

// ClientID returns the configured application UID. It never returns the secret.
func (c *Client) ClientID() string {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.id
}

// HTTPError is a non-2xx response from the API.
type HTTPError struct {
	Code int
	Body string
}

func (e *HTTPError) Error() string {
	if e.Body != "" {
		return fmt.Sprintf("42 api: status %d: %s", e.Code, e.Body)
	}
	return fmt.Sprintf("42 api: status %d", e.Code)
}

// Closed reports whether the error looks like a campus whose cluster is
// offline: 42 answers 5xx (commonly 502) for such a campus rather than an
// empty list.
func (e *HTTPError) Closed() bool { return e.Code >= 500 }

// IsClosed reports whether err is an HTTPError that looks like an offline campus.
func IsClosed(err error) bool {
	var he *HTTPError
	return errors.As(err, &he) && he.Closed()
}

// Campus is the subset of a campus record that ft_alive uses.
type Campus struct {
	ID       int    `json:"id"`
	Name     string `json:"name"`
	TimeZone string `json:"time_zone"`
}

// Campuses lists every campus the API knows about.
//
// It pages until an empty page comes back. We ask for 100 per page, but this
// endpoint defaults to 30 and may silently cap the page size, so a short page
// does NOT mean the end — only an empty one does. Stopping early here would
// quietly drop most of the network's campuses.
func (c *Client) Campuses(ctx context.Context) ([]Campus, error) {
	var all []Campus
	for page := 1; page <= 100; page++ {
		q := url.Values{}
		q.Set("per_page", "100")
		q.Set("page", strconv.Itoa(page))
		resp, err := c.get(ctx, "/v2/campus", q)
		if err != nil {
			return nil, err
		}
		if resp.StatusCode != http.StatusOK {
			return nil, statusError(resp)
		}
		var batch []Campus
		err = json.NewDecoder(resp.Body).Decode(&batch)
		resp.Body.Close()
		if err != nil {
			return nil, err
		}
		if len(batch) == 0 {
			break
		}
		all = append(all, batch...)
	}
	return all, nil
}

// ActiveSessions returns the number of currently-open login sessions at a
// campus. An offline campus yields an HTTPError for which IsClosed is true.
func (c *Client) ActiveSessions(ctx context.Context, campusID int) (int, error) {
	path := fmt.Sprintf("/v2/campus/%d/locations", campusID)
	q := url.Values{}
	q.Set("filter[active]", "true")
	q.Set("per_page", "100")

	resp, err := c.get(ctx, path, q)
	if err != nil {
		return 0, err
	}
	if resp.StatusCode != http.StatusOK {
		return 0, statusError(resp)
	}

	// 42 list endpoints report the unpaginated total in X-Total; prefer it so
	// we spend one request instead of paging through every session.
	if total := strings.TrimSpace(resp.Header.Get("X-Total")); total != "" {
		if n, perr := strconv.Atoi(total); perr == nil {
			drain(resp)
			return n, nil
		}
	}

	// Fallback: count the array ourselves, paging until an empty page.
	var batch []json.RawMessage
	if err := json.NewDecoder(resp.Body).Decode(&batch); err != nil {
		resp.Body.Close()
		return 0, err
	}
	resp.Body.Close()
	count := len(batch)
	for page := 2; len(batch) > 0 && page <= 100; page++ {
		q.Set("page", strconv.Itoa(page))
		r, err := c.get(ctx, path, q)
		if err != nil {
			return count, err
		}
		batch = nil
		if r.StatusCode == http.StatusOK {
			_ = json.NewDecoder(r.Body).Decode(&batch)
		}
		r.Body.Close()
		count += len(batch)
	}
	return count, nil
}

// get performs an authenticated GET with rate limiting, refreshing the token on
// 401 and backing off on 429.
func (c *Client) get(ctx context.Context, path string, q url.Values) (*http.Response, error) {
	var lastErr error
	for attempt := 0; attempt < 3; attempt++ {
		tok, err := c.accessToken(ctx)
		if err != nil {
			return nil, err
		}

		u := c.base + path
		if len(q) > 0 {
			u += "?" + q.Encode()
		}
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, u, nil)
		if err != nil {
			return nil, err
		}
		req.Header.Set("Authorization", "Bearer "+tok)
		req.Header.Set("Accept", "application/json")

		if err := c.limiter.Wait(ctx); err != nil {
			return nil, err
		}
		resp, err := c.http.Do(req)
		if err != nil {
			lastErr = err
			continue
		}

		switch resp.StatusCode {
		case http.StatusUnauthorized:
			drain(resp)
			c.invalidate()
			lastErr = &HTTPError{Code: resp.StatusCode}
			continue
		case http.StatusTooManyRequests:
			wait := retryAfter(resp)
			drain(resp)
			lastErr = &HTTPError{Code: resp.StatusCode}
			select {
			case <-time.After(wait):
			case <-ctx.Done():
				return nil, ctx.Err()
			}
			continue
		default:
			return resp, nil
		}
	}
	if lastErr == nil {
		lastErr = errors.New("42 api: request failed")
	}
	return nil, lastErr
}

// accessToken returns a valid bearer token, fetching a fresh one when needed.
func (c *Client) accessToken(ctx context.Context) (string, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.token != "" && time.Now().Before(c.expiry) {
		return c.token, nil
	}
	if c.id == "" || c.secret == "" {
		return "", ErrNoCredentials
	}

	form := url.Values{}
	form.Set("grant_type", "client_credentials")
	form.Set("client_id", c.id)
	form.Set("client_secret", c.secret)

	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.base+"/oauth/token", strings.NewReader(form.Encode()))
	if err != nil {
		return "", err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")

	if err := c.limiter.Wait(ctx); err != nil {
		return "", err
	}
	resp, err := c.http.Do(req)
	if err != nil {
		return "", err
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(io.LimitReader(resp.Body, maxBody))
	if resp.StatusCode != http.StatusOK {
		return "", &HTTPError{Code: resp.StatusCode, Body: strings.TrimSpace(string(body))}
	}

	var tok struct {
		AccessToken string `json:"access_token"`
		ExpiresIn   int    `json:"expires_in"`
	}
	if err := json.Unmarshal(body, &tok); err != nil {
		return "", err
	}
	if tok.AccessToken == "" {
		return "", errors.New("42 api: empty access token")
	}
	c.token = tok.AccessToken
	ttl := time.Duration(tok.ExpiresIn) * time.Second
	if ttl <= 0 {
		ttl = 2 * time.Hour
	}
	// Renew a minute early to avoid racing expiry.
	c.expiry = time.Now().Add(ttl - time.Minute)
	return c.token, nil
}

func (c *Client) invalidate() {
	c.mu.Lock()
	c.token = ""
	c.expiry = time.Time{}
	c.mu.Unlock()
}

func statusError(resp *http.Response) error {
	body, _ := io.ReadAll(io.LimitReader(resp.Body, maxBody))
	resp.Body.Close()
	return &HTTPError{Code: resp.StatusCode, Body: strings.TrimSpace(string(body))}
}

func drain(resp *http.Response) {
	_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, maxBody))
	resp.Body.Close()
}

func retryAfter(resp *http.Response) time.Duration {
	if v := strings.TrimSpace(resp.Header.Get("Retry-After")); v != "" {
		if secs, err := strconv.Atoi(v); err == nil && secs >= 0 {
			return time.Duration(secs) * time.Second
		}
	}
	return time.Second
}
