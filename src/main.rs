use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;
use std::time::Duration;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};

use ost_cli::ost::{self, Cancel, Client, ClientConfig, Options, ProgressFn};
use ost_cli::output;
use ost_cli::tlsutil::{self, Action, ProbeError};

/// Set at build time via the `OST_CLI_VERSION` environment variable.
const VERSION: &str = match option_env!("OST_CLI_VERSION") {
    Some(v) => v,
    None => "dev",
};

const EXIT_OK: u8 = 0;
const EXIT_USAGE: u8 = 1;
const EXIT_NETWORK: u8 = 2;
const EXIT_TLS: u8 = 3;
const EXIT_PARTIAL: u8 = 4;
const EXIT_INTERRUPTED: i32 = 130;

const EXAMPLES: &str = "\
Examples:
  ost-cli -s http://192.168.0.103:3000
  ost-cli -s https://speedtest.example.com -d 10 --json
  ost-cli -s https://192.168.0.103:3001 -k";

/// Run an internet speed test against an OpenSpeedTest server.
#[derive(Parser, Debug)]
#[command(
    name = "ost-cli",
    override_usage = "ost-cli --server <url> [flags]",
    disable_version_flag = true,
    after_help = EXAMPLES
)]
struct Cli {
    /// OpenSpeedTest server base URL (required)
    #[arg(short = 's', long, value_name = "URL")]
    server: Option<String>,

    /// Emit JSON result on stdout
    #[arg(long)]
    json: bool,

    /// Skip TLS certificate verification
    #[arg(short = 'k', long)]
    insecure: bool,

    /// Auto-accept TLS certificate warnings (non-interactive)
    #[arg(short = 'y', long)]
    yes: bool,

    /// Parallel HTTP streams (1-32)
    #[arg(
        short = 'c',
        long,
        default_value_t = 6,
        allow_negative_numbers = true,
        value_name = "N"
    )]
    connections: i64,

    /// Seconds per download/upload phase
    #[arg(
        short = 'd',
        long,
        default_value_t = 15.0,
        allow_negative_numbers = true,
        value_name = "SECONDS"
    )]
    duration: f64,

    /// Skip upload test
    #[arg(long)]
    no_upload: bool,

    /// Skip download test
    #[arg(long)]
    no_download: bool,

    /// Print version and exit
    #[arg(short = 'V', long)]
    version: bool,
}

fn main() -> ExitCode {
    ExitCode::from(run())
}

fn run() -> u8 {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return match e.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => EXIT_OK,
                _ => EXIT_USAGE,
            };
        }
    };

    if cli.version {
        println!("ost-cli {VERSION}");
        return EXIT_OK;
    }

    let Some(server) = cli.server.as_deref().filter(|s| !s.is_empty()) else {
        eprintln!("error: --server is required\n");
        let _ = Cli::command().write_help(&mut io::stderr());
        return EXIT_USAGE;
    };
    if !(1..=32).contains(&cli.connections) {
        eprintln!("error: --connections must be between 1 and 32");
        return EXIT_USAGE;
    }
    let duration = match Duration::try_from_secs_f64(cli.duration) {
        Ok(d) if cli.duration > 0.0 => d,
        _ => {
            eprintln!("error: --duration must be positive");
            return EXIT_USAGE;
        }
    };

    let base = match ost::parse_server_url(server) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return EXIT_USAGE;
        }
    };

    let mut insecure = false;
    if base.scheme == "https" {
        if cli.insecure {
            eprintln!("WARNING: TLS certificate verification is disabled (--insecure)");
            insecure = true;
        } else {
            match tlsutil::probe_tls(&base, Duration::from_secs(15)) {
                Ok(()) => {}
                Err(ProbeError::Other(m)) => {
                    eprintln!("error: {m}");
                    return EXIT_NETWORK;
                }
                Err(ProbeError::Cert(cf)) => {
                    eprint!("{}", tlsutil::format_cert_warning(&cf));
                    let tty = io::stdin().is_terminal();
                    match tlsutil::decide_action(tty, false, cli.yes) {
                        Action::Yes => {
                            eprintln!("WARNING: continuing with TLS verification disabled (--yes)");
                        }
                        Action::Prompt => {
                            let accepted =
                                tlsutil::confirm_accept(&mut io::stdin().lock(), &mut io::stderr());
                            match accepted {
                                Ok(true) => eprintln!(
                                    "WARNING: continuing with TLS verification disabled for this run"
                                ),
                                Ok(false) => {
                                    eprintln!("Aborted: certificate not accepted.");
                                    return EXIT_TLS;
                                }
                                Err(e) => {
                                    eprintln!("error: {e}");
                                    return EXIT_TLS;
                                }
                            }
                        }
                        Action::Refuse | Action::Insecure => {
                            eprintln!("Refusing to continue without TLS verification.");
                            eprintln!("Re-run with -k/--insecure or -y/--yes to proceed.");
                            return EXIT_TLS;
                        }
                    }
                    insecure = true;
                }
            }
        }
    }

    let client = Client::new(
        base,
        &ClientConfig {
            user_agent: format!("ost-cli/{VERSION}"),
            insecure,
        },
    );

    // First Ctrl-C / SIGTERM stops the test and reports what was measured;
    // a second one exits immediately.
    let cancel = Cancel::new();
    {
        let cancel = cancel.clone();
        let _ = ctrlc::set_handler(move || {
            if cancel.is_cancelled() {
                std::process::exit(EXIT_INTERRUPTED);
            }
            cancel.cancel();
        });
    }

    let on_progress: Option<ProgressFn> = if !cli.json && io::stderr().is_terminal() {
        Some(Box::new(|msg: &str| eprintln!("{msg}")))
    } else {
        None
    };
    let opt = Options {
        connections: cli.connections as usize,
        duration,
        ping_samples: 10,
        skip_download: cli.no_download,
        skip_upload: cli.no_upload,
        on_progress,
    };

    let (res, err) = client.run(&cancel, &opt);

    let mut stdout = io::stdout().lock();
    if cli.json {
        if let Err(e) = output::json(&mut stdout, &res, VERSION) {
            eprintln!("error: write json: {e}");
            return EXIT_NETWORK;
        }
    } else if err.is_none() || res.ping.samples > 0 {
        // Print human results when there is something useful.
        let _ = output::human(&mut stdout, &res);
    }
    let _ = stdout.flush();

    match err {
        None => EXIT_OK,
        Some(e) => {
            eprintln!("error: {e}");
            if res.download.is_some() || res.upload.is_some() {
                EXIT_PARTIAL
            } else if e.is_cert_error() {
                EXIT_TLS
            } else {
                EXIT_NETWORK
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_short_and_long_flags() {
        let c = Cli::try_parse_from([
            "ost-cli", "-s", "http://h", "-c", "4", "-d", "2.5", "-k", "-y", "--json",
        ])
        .unwrap();
        assert_eq!(c.server.as_deref(), Some("http://h"));
        assert_eq!(c.connections, 4);
        assert_eq!(c.duration, 2.5);
        assert!(c.insecure && c.yes && c.json);
        let c = Cli::try_parse_from([
            "ost-cli",
            "--server=http://h",
            "--no-upload",
            "--no-download",
        ])
        .unwrap();
        assert!(c.no_upload && c.no_download);
        assert_eq!(c.connections, 6);
        assert_eq!(c.duration, 15.0);
    }
}
