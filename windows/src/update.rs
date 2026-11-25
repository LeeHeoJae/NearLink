//! Looks for a newer NearLink on GitHub Releases. The check only reads the latest release tag;
//! nothing is downloaded or installed, and the user opens the release page to update.
use crate::i18n::t;
use std::{
    thread,
    time::{Duration, Instant},
};
use windows_future::AsyncStatus;
use windows::{
    Foundation::Uri,
    Web::Http::HttpClient,
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
};

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/LeeHeoJae/NearLink/releases/latest";
const RELEASES: &str = "https://github.com/LeeHeoJae/NearLink/releases/tag/";
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BODY: usize = 1 << 20;

/// Parses `1.2.3` or `v1.2.3`. Anything else (pre-release suffixes, empty parts) is rejected so
/// an unexpected tag is never offered as an update.
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let text = text.trim();
    let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
    let parts: Vec<u64> = text
        .split('.')
        .map(|part| {
            if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit()) {
                None
            } else {
                part.parse().ok()
            }
        })
        .collect::<Option<_>>()?;
    (1..=4).contains(&parts.len()).then_some(parts)
}

/// Whether `candidate` is a strictly higher version than `current`; unparsable input is never newer.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some(mut candidate), Some(mut current)) = (parse_version(candidate), parse_version(current))
    else {
        return false;
    };
    let length = candidate.len().max(current.len());
    candidate.resize(length, 0);
    current.resize(length, 0);
    candidate > current
}

/// The release page for a validated version. The URL is built from the version rather than taken
/// from the response, so the server cannot choose where the app sends the user.
pub fn release_url(version: &str) -> Option<String> {
    let parts = parse_version(version)?;
    let version: Vec<String> = parts.iter().map(u64::to_string).collect();
    Some(format!("{RELEASES}{}", version.join(".")))
}

fn latest_tag(body: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = value
        .get("tag_name")
        .and_then(|tag| tag.as_str())
        .ok_or_else(|| t("The update server sent an unexpected response.").to_string())?;
    let parts = parse_version(tag)
        .ok_or_else(|| t("The update server sent an unexpected response.").to_string())?;
    let version: Vec<String> = parts.iter().map(u64::to_string).collect();
    Ok(version.join("."))
}

fn failed() -> String {
    t("Couldn't check for updates. Check your internet connection.").to_string()
}

fn fetch() -> windows::core::Result<Option<String>> {
    let client = HttpClient::new()?;
    let headers = client.DefaultRequestHeaders()?;
    headers.UserAgent()?.TryParseAdd(&format!("NearLink/{CURRENT}").into())?;
    headers.Accept()?.TryParseAdd(&"application/vnd.github+json".into())?;
    let request = client.GetAsync(&Uri::CreateUri(&LATEST.into())?)?;
    let deadline = Instant::now() + TIMEOUT;
    while request.Status()? == AsyncStatus::Started {
        if Instant::now() >= deadline {
            let _ = request.Cancel();
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let response = request.GetResults()?;
    if !response.IsSuccessStatusCode()? {
        return Ok(None);
    }
    let read = response.Content()?.ReadAsStringAsync()?;
    while read.Status()? == AsyncStatus::Started {
        if Instant::now() >= deadline {
            let _ = read.Cancel();
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let body = read.GetResults()?.to_string_lossy();
    Ok((body.len() <= MAX_BODY).then_some(body))
}

/// Returns the latest released version, e.g. `0.3.0`. Blocks; run it on a worker thread.
pub fn fetch_latest() -> Result<String, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let result = match fetch() {
        Ok(Some(body)) => latest_tag(&body),
        _ => Err(failed()),
    };
    unsafe { CoUninitialize() };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically_and_ignore_the_v_prefix() {
        assert!(is_newer("0.3.0", "0.2.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("0.2.0.1", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
    }

    #[test]
    fn unexpected_tags_are_never_updates() {
        for tag in ["", "v", "latest", "0.3.0-beta", "1..2", "1.2.x", "1.2.3.4.5", "-1.0", "99999999999.0"] {
            assert!(!is_newer(tag, "0.2.0"), "{tag}");
            assert!(release_url(tag).is_none(), "{tag}");
        }
    }

    #[test]
    fn release_url_is_built_from_the_version() {
        assert_eq!(
            release_url("v0.3.0").as_deref(),
            Some("https://github.com/LeeHeoJae/NearLink/releases/tag/0.3.0")
        );
    }

    #[test]
    fn latest_tag_reads_tag_name_only() {
        assert_eq!(latest_tag(r#"{"tag_name":"v0.3.0","html_url":"https://example.com"}"#).unwrap(), "0.3.0");
        assert!(latest_tag(r#"{"tag_name":"nightly"}"#).is_err());
        assert!(latest_tag(r#"{"message":"Not Found"}"#).is_err());
        assert!(latest_tag("not json").is_err());
    }

    #[test]
    #[ignore = "needs network access to api.github.com"]
    fn fetches_the_latest_release_from_github() {
        let latest = fetch_latest().unwrap();
        assert!(parse_version(&latest).is_some());
        assert!(release_url(&latest).is_some());
    }

    #[test]
    fn the_running_version_is_valid() {
        assert!(parse_version(CURRENT).is_some());
    }
}
