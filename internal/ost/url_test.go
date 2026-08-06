package ost

import "testing"

func TestParseServerURL_HTTP(t *testing.T) {
	b, err := ParseServerURL("http://192.168.0.103:3000/")
	if err != nil {
		t.Fatal(err)
	}
	if b.Scheme != "http" || b.Host != "192.168.0.103:3000" {
		t.Fatalf("got %+v", b)
	}
	if got := b.Endpoint("/downloading"); got != "http://192.168.0.103:3000/downloading" {
		t.Fatalf("endpoint %q", got)
	}
}

func TestParseServerURL_RejectFTP(t *testing.T) {
	if _, err := ParseServerURL("ftp://x"); err == nil {
		t.Fatal("expected error")
	}
}

func TestParseServerURL_PathPrefix(t *testing.T) {
	b, err := ParseServerURL("https://example.com/speed/")
	if err != nil {
		t.Fatal(err)
	}
	if got := b.Endpoint("/upload"); got != "https://example.com/speed/upload" {
		t.Fatalf("got %q", got)
	}
}

func TestParseServerURL_Empty(t *testing.T) {
	if _, err := ParseServerURL("  "); err == nil {
		t.Fatal("expected error")
	}
}
