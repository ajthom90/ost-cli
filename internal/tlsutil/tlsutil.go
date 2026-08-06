package tlsutil

import (
	"bufio"
	"context"
	"crypto/tls"
	"crypto/x509"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strings"
	"time"
)

// DefaultHTTPClient returns an HTTP client with system TLS verification.
func DefaultHTTPClient(timeout time.Duration) *http.Client {
	return &http.Client{
		Timeout:   timeout,
		Transport: baseTransport(false),
	}
}

// InsecureHTTPClient returns an HTTP client that skips TLS verification.
func InsecureHTTPClient(timeout time.Duration) *http.Client {
	return &http.Client{
		Timeout:   timeout,
		Transport: baseTransport(true),
	}
}

func baseTransport(insecure bool) *http.Transport {
	return &http.Transport{
		Proxy: http.ProxyFromEnvironment,
		DialContext: (&net.Dialer{
			Timeout:   10 * time.Second,
			KeepAlive: 30 * time.Second,
		}).DialContext,
		ForceAttemptHTTP2:     true,
		MaxIdleConns:          32,
		IdleConnTimeout:       90 * time.Second,
		TLSHandshakeTimeout:   10 * time.Second,
		ExpectContinueTimeout: 1 * time.Second,
		TLSClientConfig: &tls.Config{
			InsecureSkipVerify: insecure, //nolint:gosec // intentional for -k / accepted self-signed
			MinVersion:         tls.VersionTLS12,
		},
	}
}

// CertFailure describes a TLS certificate verification failure.
type CertFailure struct {
	URL       string
	Err       error
	PeerCerts []*x509.Certificate
}

func (c CertFailure) Error() string {
	if c.Err != nil {
		return c.Err.Error()
	}
	return "tls certificate verification failed"
}

// Unwrap returns the underlying error.
func (c CertFailure) Unwrap() error { return c.Err }

// IsCertError reports whether err is or wraps a certificate verification failure.
func IsCertError(err error) bool {
	if err == nil {
		return false
	}
	var cf CertFailure
	if errors.As(err, &cf) {
		return true
	}
	var x509Err x509.CertificateInvalidError
	var unk x509.UnknownAuthorityError
	var host x509.HostnameError
	if errors.As(err, &x509Err) || errors.As(err, &unk) || errors.As(err, &host) {
		return true
	}
	// Go wraps many TLS errors; string match is a last resort for net/http
	msg := err.Error()
	return strings.Contains(msg, "certificate") ||
		strings.Contains(msg, "x509:") ||
		strings.Contains(msg, "tls:")
}

// ProbeTLS dials the host with certificate verification and returns CertFailure on verify errors.
func ProbeTLS(ctx context.Context, rawURL string) error {
	u, err := url.Parse(rawURL)
	if err != nil {
		return err
	}
	if u.Scheme != "https" {
		return nil
	}
	host := u.Host
	if !strings.Contains(host, ":") {
		host = host + ":443"
	}

	d := tls.Dialer{
		NetDialer: &net.Dialer{Timeout: 10 * time.Second},
		Config: &tls.Config{
			ServerName: u.Hostname(),
			MinVersion: tls.VersionTLS12,
		},
	}
	conn, err := d.DialContext(ctx, "tcp", host)
	if err != nil {
		cf := CertFailure{URL: rawURL, Err: err}
		if tlsConn, ok := conn.(*tls.Conn); ok {
			_ = tlsConn
		}
		// Try insecure dial to extract peer certs for warning text
		if IsCertError(err) {
			cf.PeerCerts = peerCertsInsecure(ctx, host, u.Hostname())
			return cf
		}
		return err
	}
	_ = conn.Close()
	return nil
}

func peerCertsInsecure(ctx context.Context, host, serverName string) []*x509.Certificate {
	d := tls.Dialer{
		NetDialer: &net.Dialer{Timeout: 10 * time.Second},
		Config: &tls.Config{
			ServerName:         serverName,
			InsecureSkipVerify: true, //nolint:gosec
			MinVersion:         tls.VersionTLS12,
		},
	}
	conn, err := d.DialContext(ctx, "tcp", host)
	if err != nil {
		return nil
	}
	defer conn.Close()
	tlsConn, ok := conn.(*tls.Conn)
	if !ok {
		return nil
	}
	state := tlsConn.ConnectionState()
	return state.PeerCertificates
}

// FormatCertWarning builds a multi-line warning for stderr.
func FormatCertWarning(cf CertFailure) string {
	var b strings.Builder
	fmt.Fprintf(&b, "WARNING: TLS certificate verification failed for %s\n", cf.URL)
	if cf.Err != nil {
		fmt.Fprintf(&b, "  reason: %v\n", cf.Err)
	}
	if len(cf.PeerCerts) > 0 {
		cert := cf.PeerCerts[0]
		fmt.Fprintf(&b, "  subject: %s\n", cert.Subject.String())
		fmt.Fprintf(&b, "  issuer:  %s\n", cert.Issuer.String())
		fmt.Fprintf(&b, "  notAfter: %s\n", cert.NotAfter.UTC().Format(time.RFC3339))
	}
	return b.String()
}

// ConfirmAccept prompts the user to accept an untrusted certificate.
func ConfirmAccept(r io.Reader, w io.Writer) (bool, error) {
	fmt.Fprint(w, "\nAccept this certificate and continue? [y/N]: ")
	br := bufio.NewReader(r)
	line, err := br.ReadString('\n')
	if err != nil && !errors.Is(err, io.EOF) {
		return false, err
	}
	line = strings.TrimSpace(strings.ToLower(line))
	return line == "y" || line == "yes", nil
}

// Action is the TLS policy decision.
type Action string

const (
	ActionProceed  Action = "proceed"  // verified or already accepted
	ActionPrompt   Action = "prompt"   // ask the user
	ActionInsecure Action = "insecure" // -k
	ActionRefuse   Action = "refuse"   // non-interactive without -y
	ActionYes      Action = "yes"      // -y auto-accept
)

// DecideAction chooses how to handle a certificate failure.
func DecideAction(stdinIsTTY, insecure, yes bool) Action {
	if insecure {
		return ActionInsecure
	}
	if yes {
		return ActionYes
	}
	if !stdinIsTTY {
		return ActionRefuse
	}
	return ActionPrompt
}
