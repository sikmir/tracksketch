//! Minimal HTTP over libcurl (already a dependency of MapLibre Native).

use anyhow::{Context, Result, bail};
use curl::easy::{Easy, List};
use std::path::PathBuf;

fn handle(url: &str) -> Result<Easy> {
    let mut h = Easy::new();
    h.url(url)?;
    h.follow_location(true)?;
    h.useragent(concat!("tracksketch/", env!("CARGO_PKG_VERSION")))?;
    h.connect_timeout(std::time::Duration::from_secs(20))?;
    h.timeout(std::time::Duration::from_secs(180))?;
    Ok(h)
}

fn perform(mut h: Easy, what: &str) -> Result<(u32, Vec<u8>)> {
    let mut body = Vec::new();
    {
        let mut t = h.transfer();
        t.write_function(|d| {
            body.extend_from_slice(d);
            Ok(d.len())
        })?;
        t.perform().with_context(|| what.to_string())?;
    }
    Ok((h.response_code()?, body))
}

/// Fetches `url`. Returns None on 404, an error on any other failure.
pub fn get(url: &str) -> Result<Option<Vec<u8>>> {
    match perform(handle(url)?, &format!("GET {url}"))? {
        (200, b) => Ok(Some(b)),
        (404, _) => Ok(None),
        (c, _) => bail!("GET {url}: HTTP {c}"),
    }
}

/// POSTs `body` as application/x-www-form-urlencoded `field`.
pub fn post_form(url: &str, field: &str, body: &str) -> Result<Vec<u8>> {
    let mut h = handle(url)?;
    let mut e = Easy::new();
    let data = format!("{field}={}", e.url_encode(body.as_bytes()));
    h.post(true)?;
    h.post_fields_copy(data.as_bytes())?;
    let mut headers = List::new();
    headers.append("Content-Type: application/x-www-form-urlencoded")?;
    h.http_headers(headers)?;
    match perform(h, &format!("POST {url}"))? {
        (200, b) => Ok(b),
        // An HTML error page says no more than its status.
        (c, b) if b.trim_ascii_start().starts_with(b"<") => bail!("POST {url}: HTTP {c}"),
        (c, b) => bail!(
            "POST {url}: HTTP {c}: {}",
            String::from_utf8_lossy(&b[..b.len().min(300)])
        ),
    }
}

/// $XDG_CACHE_HOME/tracksketch (or ~/.cache/tracksketch).
pub fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("tracksketch")
}
