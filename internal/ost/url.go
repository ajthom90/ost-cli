package ost

import (
	"fmt"
	"net/url"
	"strings"
)

// BaseURL is a normalized OpenSpeedTest server base.
type BaseURL struct {
	Scheme     string // http or https
	Host       string // host:port
	PathPrefix string // no trailing slash; may be empty
	Raw        string // scheme://host[/prefix] without trailing slash
}

// ParseServerURL parses and validates an OpenSpeedTest server base URL.
func ParseServerURL(raw string) (*BaseURL, error) {
	raw = strings.TrimSpace(raw)
	if raw == "" {
		return nil, fmt.Errorf("server URL is required")
	}
	u, err := url.Parse(raw)
	if err != nil {
		return nil, fmt.Errorf("invalid server URL: %w", err)
	}
	if u.Scheme != "http" && u.Scheme != "https" {
		return nil, fmt.Errorf("server URL scheme must be http or https, got %q", u.Scheme)
	}
	if u.Host == "" {
		return nil, fmt.Errorf("server URL must include a host")
	}

	prefix := strings.TrimSuffix(u.EscapedPath(), "/")
	if prefix == "/" {
		prefix = ""
	}

	b := &BaseURL{
		Scheme:     u.Scheme,
		Host:       u.Host,
		PathPrefix: prefix,
	}
	b.Raw = u.Scheme + "://" + u.Host + prefix
	return b, nil
}

// Endpoint joins the base with a path that starts with "/" (e.g. /downloading).
func (b *BaseURL) Endpoint(path string) string {
	if !strings.HasPrefix(path, "/") {
		path = "/" + path
	}
	return b.Raw + path
}
