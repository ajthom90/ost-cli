use std::fmt;

/// A normalized OpenSpeedTest server base URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseUrl {
    /// `http` or `https`.
    pub scheme: String,
    /// `host[:port]` as given (IPv6 literals keep their brackets).
    pub host: String,
    /// Path prefix without a trailing slash; may be empty.
    pub path_prefix: String,
    /// `scheme://host[/prefix]` without a trailing slash.
    pub raw: String,
}

/// Error returned by [`parse_server_url`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlError(String);

impl fmt::Display for UrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UrlError {}

/// Parses and validates an OpenSpeedTest server base URL.
///
/// Query strings and fragments are dropped; only scheme, authority and path are kept.
pub fn parse_server_url(raw: &str) -> Result<BaseUrl, UrlError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(UrlError("server URL is required".into()));
    }
    let Some((scheme, rest)) = raw.split_once("://") else {
        let scheme = raw.split_once(':').map(|(s, _)| s).unwrap_or("");
        return Err(UrlError(format!(
            "server URL scheme must be http or https, got {scheme:?}"
        )));
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(UrlError(format!(
            "server URL scheme must be http or https, got {scheme:?}"
        )));
    }

    // Drop fragment and query.
    let rest = rest.split('#').next().unwrap_or("");
    let rest = rest.split('?').next().unwrap_or("");

    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    // Userinfo is not used by OpenSpeedTest; strip it from the host.
    let host = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    if host.is_empty() {
        return Err(UrlError("server URL must include a host".into()));
    }
    if host.chars().any(|c| c.is_whitespace()) {
        return Err(UrlError(format!(
            "invalid server URL: invalid host {host:?}"
        )));
    }
    if let Some(port) = port_part(host)
        && (!port.chars().all(|c| c.is_ascii_digit()) || port.parse::<u16>().is_err())
    {
        return Err(UrlError(format!(
            "invalid server URL: invalid port {port:?}"
        )));
    }

    let prefix = path.trim_end_matches('/').to_string();
    let raw = format!("{scheme}://{host}{prefix}");
    Ok(BaseUrl {
        scheme,
        host: host.to_string(),
        path_prefix: prefix,
        raw,
    })
}

/// Returns the text after the port colon, if the host has one.
fn port_part(host: &str) -> Option<&str> {
    if let Some(rest) = host.strip_prefix('[') {
        // [v6]:port
        let (_, after) = rest.split_once(']')?;
        after.strip_prefix(':')
    } else {
        host.rsplit_once(':').map(|(_, p)| p)
    }
}

impl BaseUrl {
    /// Joins the base with `path` (a leading `/` is added if missing).
    pub fn endpoint(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("{}{}", self.raw, path)
        } else {
            format!("{}/{}", self.raw, path)
        }
    }

    /// Host name without port or IPv6 brackets.
    pub fn hostname(&self) -> &str {
        if let Some(rest) = self.host.strip_prefix('[') {
            return rest.split(']').next().unwrap_or(rest);
        }
        match self.host.rsplit_once(':') {
            Some((h, _)) => h,
            None => &self.host,
        }
    }

    /// Explicit port, or the scheme's default (80 / 443).
    pub fn port(&self) -> u16 {
        port_part(&self.host)
            .and_then(|p| p.parse().ok())
            .unwrap_or(if self.scheme == "https" { 443 } else { 80 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http() {
        let b = parse_server_url("http://192.168.0.103:3000/").unwrap();
        assert_eq!(b.scheme, "http");
        assert_eq!(b.host, "192.168.0.103:3000");
        assert_eq!(
            b.endpoint("/downloading"),
            "http://192.168.0.103:3000/downloading"
        );
        assert_eq!(b.hostname(), "192.168.0.103");
        assert_eq!(b.port(), 3000);
    }

    #[test]
    fn reject_ftp() {
        assert!(parse_server_url("ftp://x").is_err());
    }

    #[test]
    fn path_prefix() {
        let b = parse_server_url("https://example.com/speed/").unwrap();
        assert_eq!(b.endpoint("/upload"), "https://example.com/speed/upload");
        assert_eq!(b.port(), 443);
    }

    #[test]
    fn empty() {
        assert!(parse_server_url("  ").is_err());
    }

    #[test]
    fn missing_host() {
        assert!(parse_server_url("http:///foo").is_err());
        assert!(parse_server_url("example.com").is_err());
    }

    #[test]
    fn ipv6() {
        let b = parse_server_url("https://[::1]:3001").unwrap();
        assert_eq!(b.hostname(), "::1");
        assert_eq!(b.port(), 3001);
        assert_eq!(b.raw, "https://[::1]:3001");
    }

    #[test]
    fn drops_query() {
        let b = parse_server_url("http://h:1/p?x=1#f").unwrap();
        assert_eq!(b.raw, "http://h:1/p");
    }

    #[test]
    fn bad_port() {
        assert!(parse_server_url("http://h:abc").is_err());
        assert!(parse_server_url("http://h:").is_err());
        assert!(parse_server_url("http://h:99999").is_err());
        assert!(parse_server_url("http://h:65536").is_err());
        assert_eq!(parse_server_url("http://h:65535").unwrap().port(), 65535);
    }
}
