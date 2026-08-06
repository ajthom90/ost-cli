package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/ajthom90/ost-cli/internal/ost"
	"github.com/ajthom90/ost-cli/internal/output"
	"github.com/ajthom90/ost-cli/internal/tlsutil"
	"golang.org/x/term"
)

// Set via -ldflags "-X main.version=..."
var version = "dev"

const (
	exitOK      = 0
	exitUsage   = 1
	exitNetwork = 2
	exitTLS     = 3
	exitPartial = 4
)

func main() {
	os.Exit(run(os.Args[1:]))
}

func run(args []string) int {
	fs := flag.NewFlagSet("ost-cli", flag.ContinueOnError)
	fs.SetOutput(os.Stderr)

	var (
		server      string
		jsonOut     bool
		insecure    bool
		yes         bool
		connections int
		durationSec float64
		noUpload    bool
		noDownload  bool
		showVersion bool
	)

	fs.StringVar(&server, "server", "", "OpenSpeedTest server base URL (required)")
	fs.StringVar(&server, "s", "", "OpenSpeedTest server base URL (required)")
	fs.BoolVar(&jsonOut, "json", false, "emit JSON result on stdout")
	fs.BoolVar(&insecure, "insecure", false, "skip TLS certificate verification")
	fs.BoolVar(&insecure, "k", false, "skip TLS certificate verification")
	fs.BoolVar(&yes, "yes", false, "auto-accept TLS certificate warnings (non-interactive)")
	fs.BoolVar(&yes, "y", false, "auto-accept TLS certificate warnings (non-interactive)")
	fs.IntVar(&connections, "connections", 6, "parallel HTTP streams (1-32)")
	fs.IntVar(&connections, "c", 6, "parallel HTTP streams (1-32)")
	fs.Float64Var(&durationSec, "duration", 15, "seconds per download/upload phase")
	fs.Float64Var(&durationSec, "d", 15, "seconds per download/upload phase")
	fs.BoolVar(&noUpload, "no-upload", false, "skip upload test")
	fs.BoolVar(&noDownload, "no-download", false, "skip download test")
	fs.BoolVar(&showVersion, "version", false, "print version and exit")
	fs.BoolVar(&showVersion, "V", false, "print version and exit")

	fs.Usage = func() {
		fmt.Fprintf(os.Stderr, "Usage: ost-cli --server <url> [flags]\n\n")
		fmt.Fprintf(os.Stderr, "Run an internet speed test against an OpenSpeedTest server.\n\n")
		fmt.Fprintf(os.Stderr, "Flags:\n")
		fs.PrintDefaults()
		fmt.Fprintf(os.Stderr, "\nExamples:\n")
		fmt.Fprintf(os.Stderr, "  ost-cli -s http://192.168.0.103:3000\n")
		fmt.Fprintf(os.Stderr, "  ost-cli -s https://speedtest.example.com -d 10 --json\n")
		fmt.Fprintf(os.Stderr, "  ost-cli -s https://192.168.0.103:3001 -k\n")
	}

	if err := fs.Parse(args); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return exitOK
		}
		return exitUsage
	}

	if showVersion {
		fmt.Printf("ost-cli %s\n", version)
		return exitOK
	}

	if server == "" {
		fmt.Fprintln(os.Stderr, "error: --server is required")
		fs.Usage()
		return exitUsage
	}
	if connections < 1 || connections > 32 {
		fmt.Fprintln(os.Stderr, "error: --connections must be between 1 and 32")
		return exitUsage
	}
	if durationSec <= 0 {
		fmt.Fprintln(os.Stderr, "error: --duration must be positive")
		return exitUsage
	}
	if noUpload && noDownload {
		// still allow ping-only
	}

	base, err := ost.ParseServerURL(server)
	if err != nil {
		fmt.Fprintf(os.Stderr, "error: %v\n", err)
		return exitUsage
	}

	// Overall client timeout disabled; phase contexts bound work.
	httpClient := tlsutil.DefaultHTTPClient(0)
	skipVerify := insecure

	if base.Scheme == "https" {
		if insecure {
			fmt.Fprintln(os.Stderr, "WARNING: TLS certificate verification is disabled (--insecure)")
			httpClient = tlsutil.InsecureHTTPClient(0)
			skipVerify = true
		} else {
			ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
			probeErr := tlsutil.ProbeTLS(ctx, base.Raw)
			cancel()
			if probeErr != nil {
				if !tlsutil.IsCertError(probeErr) {
					fmt.Fprintf(os.Stderr, "error: %v\n", probeErr)
					return exitNetwork
				}
				cf := tlsutil.CertFailure{URL: base.Raw, Err: probeErr}
				var asCF tlsutil.CertFailure
				if errors.As(probeErr, &asCF) {
					cf = asCF
				}
				fmt.Fprint(os.Stderr, tlsutil.FormatCertWarning(cf))

				tty := term.IsTerminal(int(os.Stdin.Fd()))
				switch tlsutil.DecideAction(tty, false, yes) {
				case tlsutil.ActionYes:
					fmt.Fprintln(os.Stderr, "WARNING: continuing with TLS verification disabled (--yes)")
					httpClient = tlsutil.InsecureHTTPClient(0)
					skipVerify = true
				case tlsutil.ActionPrompt:
					ok, err := tlsutil.ConfirmAccept(os.Stdin, os.Stderr)
					if err != nil {
						fmt.Fprintf(os.Stderr, "error: %v\n", err)
						return exitTLS
					}
					if !ok {
						fmt.Fprintln(os.Stderr, "Aborted: certificate not accepted.")
						return exitTLS
					}
					fmt.Fprintln(os.Stderr, "WARNING: continuing with TLS verification disabled for this run")
					httpClient = tlsutil.InsecureHTTPClient(0)
					skipVerify = true
				default: // ActionRefuse
					fmt.Fprintln(os.Stderr, "Refusing to continue without TLS verification.")
					fmt.Fprintln(os.Stderr, "Re-run with -k/--insecure or -y/--yes to proceed.")
					return exitTLS
				}
			}
		}
	}
	_ = skipVerify

	client := ost.NewClient(base, httpClient)
	client.UserAgent = "ost-cli/" + version

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	opt := ost.Options{
		Connections:  connections,
		Duration:     time.Duration(durationSec * float64(time.Second)),
		PingSamples:  10,
		SkipDownload: noDownload,
		SkipUpload:   noUpload,
	}
	if !jsonOut && term.IsTerminal(int(os.Stderr.Fd())) {
		opt.OnProgress = func(msg string) {
			fmt.Fprintln(os.Stderr, msg)
		}
	}

	res, err := client.Run(ctx, opt)
	if res != nil {
		if jsonOut {
			if jerr := output.JSON(os.Stdout, res, version); jerr != nil {
				fmt.Fprintf(os.Stderr, "error: write json: %v\n", jerr)
				return exitNetwork
			}
		} else if err == nil || res.Download != nil || res.Upload != nil || res.Ping.Samples > 0 {
			// print human results when we have something useful
			if err == nil || res.Ping.Samples > 0 {
				output.Human(os.Stdout, res, version)
			}
		}
	}

	if err != nil {
		fmt.Fprintf(os.Stderr, "error: %v\n", err)
		if res != nil && (res.Download != nil || res.Upload != nil) {
			return exitPartial
		}
		if tlsutil.IsCertError(err) {
			return exitTLS
		}
		return exitNetwork
	}
	return exitOK
}
