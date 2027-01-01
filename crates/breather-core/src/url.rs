//! What a `breather://` URL may ask for. Anything else asks for nothing, as
//! any app or web page can open such a URL.

const SCHEME: &str = "breather://";
const PAUSE_MINUTES: std::ops::RangeInclusive<u32> = 1..=7 * 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The break of that name, or else the next one.
    Start {
        name: Option<String>,
    },
    Postpone,
    Skip,
    /// Without a length, until resumed.
    Pause {
        minutes: Option<u32>,
    },
    Resume,
    Reset,
    Settings,
}

pub fn parse(url: &str) -> Option<Request> {
    let (scheme, rest) = url.split_at_checked(SCHEME.len())?;
    if !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let (command, parameter) = match rest.split_once('?') {
        Some((command, query)) => (command, Some(query.split_once('=')?)),
        None => (rest, None),
    };
    Some(match (command, parameter) {
        ("start", None) => Request::Start { name: None },
        ("start", Some(("break", name))) => Request::Start {
            name: Some(decoded(name)?),
        },
        ("postpone", None) => Request::Postpone,
        ("skip", None) => Request::Skip,
        ("pause", None) => Request::Pause { minutes: None },
        ("pause", Some(("minutes", minutes))) => Request::Pause {
            minutes: Some(whole_number(minutes).filter(|n| PAUSE_MINUTES.contains(n))?),
        },
        ("resume", None) => Request::Resume,
        ("reset", None) => Request::Reset,
        ("settings", None) => Request::Settings,
        _ => return None,
    })
}

/// Digits only: no sign.
fn whole_number(text: &str) -> Option<u32> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())?
}

/// A parameter value with its `%XX` escapes resolved. `None` for a second
/// parameter, a broken escape, nothing at all, or bytes that are not UTF-8.
fn decoded(value: &str) -> Option<String> {
    if value.is_empty() || value.contains(['&', '=', '#']) {
        return None;
    }
    let mut parts = value.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (hex, rest) = part.split_at_checked(2)?;
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
        bytes.extend_from_slice(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_documented_url_is_read() {
        let named = |name: &str| Request::Start {
            name: Some(name.to_owned()),
        };
        for (url, request) in [
            ("breather://start", Request::Start { name: None }),
            ("breather://start?break=Micro", named("Micro")),
            (
                "breather://start?break=%C4%90i%20b%E1%BB%99",
                named("Đi bộ"),
            ),
            ("Breather://postpone", Request::Postpone),
            ("breather://skip", Request::Skip),
            ("breather://pause", Request::Pause { minutes: None }),
            (
                "breather://pause?minutes=30",
                Request::Pause { minutes: Some(30) },
            ),
            ("breather://resume", Request::Resume),
            ("breather://reset", Request::Reset),
            ("breather://settings", Request::Settings),
        ] {
            assert_eq!(parse(url), Some(request), "{url}");
        }
    }

    #[test]
    fn anything_else_is_ignored() {
        for url in [
            "",
            "breather:",
            "breather://",
            "breather:start",
            "https://start",
            "breathér://start",
            "breather://run",
            "breather://start/",
            "breather://start?",
            "breather://start?break=",
            "breather://start?break=a&break=b",
            "breather://start?name=a",
            "breather://start?break=%",
            "breather://start?break=%+1",
            "breather://start?break=%zz",
            "breather://start?break=%FF",
            "breather://skip?force=1",
            "breather://pause?minutes=0",
            "breather://pause?minutes=-5",
            "breather://pause?minutes=+5",
            "breather://pause?minutes=10081",
            "breather://pause?minutes=99999999999",
            "breather://pause?minutes=",
            "breather://settings#x",
        ] {
            assert_eq!(parse(url), None, "{url}");
        }
    }
}
