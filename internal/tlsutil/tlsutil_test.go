package tlsutil

import (
	"strings"
	"testing"
)

func TestDecideAction(t *testing.T) {
	cases := []struct {
		name              string
		tty, insecure, yes bool
		want              Action
	}{
		{"insecure wins", true, true, false, ActionInsecure},
		{"insecure wins over yes", true, true, true, ActionInsecure},
		{"yes", true, false, true, ActionYes},
		{"yes non-tty", false, false, true, ActionYes},
		{"prompt", true, false, false, ActionPrompt},
		{"refuse non-tty", false, false, false, ActionRefuse},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := DecideAction(tc.tty, tc.insecure, tc.yes); got != tc.want {
				t.Fatalf("got %q want %q", got, tc.want)
			}
		})
	}
}

func TestConfirmAccept(t *testing.T) {
	ok, err := ConfirmAccept(strings.NewReader("yes\n"), &strings.Builder{})
	if err != nil || !ok {
		t.Fatalf("ok=%v err=%v", ok, err)
	}
	ok, err = ConfirmAccept(strings.NewReader("n\n"), &strings.Builder{})
	if err != nil || ok {
		t.Fatalf("ok=%v err=%v", ok, err)
	}
}

func TestFormatCertWarning(t *testing.T) {
	s := FormatCertWarning(CertFailure{
		URL: "https://192.168.0.103:3001",
		Err: errString("x509: certificate signed by unknown authority"),
	})
	if !strings.Contains(s, "WARNING") || !strings.Contains(s, "192.168.0.103") {
		t.Fatalf("unexpected: %s", s)
	}
}

type errString string

func (e errString) Error() string { return string(e) }
