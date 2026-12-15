use std::fmt;

/// Errors from talking to an OpenSpeedTest server.
#[derive(Debug)]
pub enum Error {
    /// Transport or protocol failure from the HTTP client.
    Http(ureq::Error),
    /// I/O failure while reading or writing a body.
    Io(std::io::Error),
    /// The run was interrupted (Ctrl-C / SIGTERM).
    Cancelled,
    /// Any other failure, with a message.
    Msg(String),
    /// `context: inner`.
    Context(String, Box<Error>),
    /// Several independent failures, joined with `; `.
    Multi(Vec<Error>),
}

impl Error {
    pub(crate) fn msg(m: impl Into<String>) -> Self {
        Error::Msg(m.into())
    }

    pub(crate) fn context(self, ctx: impl Into<String>) -> Self {
        Error::Context(ctx.into(), Box::new(self))
    }

    /// Reports whether this error is, or contains, a TLS certificate failure.
    pub fn is_cert_error(&self) -> bool {
        match self {
            Error::Http(ureq::Error::Rustls(e)) => is_rustls_cert_error(e),
            Error::Http(ureq::Error::Io(e)) | Error::Io(e) => io_is_cert_error(e),
            Error::Context(_, inner) => inner.is_cert_error(),
            Error::Multi(errs) => errs.iter().any(Error::is_cert_error),
            _ => false,
        }
    }
}

pub(crate) fn is_rustls_cert_error(e: &rustls::Error) -> bool {
    matches!(
        e,
        rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented
    )
}

pub(crate) fn io_is_cert_error(e: &std::io::Error) -> bool {
    e.get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
        .is_some_and(is_rustls_cert_error)
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Http(e) => write!(f, "{e}"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Cancelled => f.write_str("interrupted"),
            Error::Msg(m) => f.write_str(m),
            Error::Context(ctx, inner) => write!(f, "{ctx}: {inner}"),
            Error::Multi(errs) => {
                for (i, e) in errs.iter().enumerate() {
                    if i > 0 {
                        f.write_str("; ")?;
                    }
                    write!(f, "{e}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        Error::Http(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
