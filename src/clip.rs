// Shared Windows and Android rules. All times are in seconds.
use url::Url;

pub fn web_url(input: &str) -> Option<String> {
    if input.len() > 16384 || input.chars().any(char::is_control) {
        return None;
    }
    let url = Url::parse(input.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

pub fn pasted(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let tokens = raw.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'));
    for bare in [false, true] {
        for part in tokens.clone() {
            let lower = part.to_ascii_lowercase();
            let mut url = if bare {
                let s = part.trim_start_matches(['(', '[', '{']);
                let Some((host, _)) = s.split_once('/') else {
                    continue;
                };
                if !host.contains('.') || host.contains([':', '@']) || s.contains("://") {
                    continue;
                }
                s
            } else {
                let Some(i) = lower.find("https://").or_else(|| lower.find("http://")) else {
                    continue;
                };
                &part[i..]
            };
            if part != raw || url != raw {
                url = url.trim_end_matches([',', '!', ';', ']', '}', '.', '。', '，', '”', '’']);
                while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
                    url = &url[..url.len() - 1];
                }
            }
            let valid = if bare {
                web_url(&format!("https://{url}"))
            } else {
                web_url(url)
            };
            if valid.is_some() {
                return valid;
            }
        }
    }
    None
}

pub fn time(seconds: f64) -> String {
    let n = (seconds * 100.).round() as u64;
    let short = format!("{:02}:{:02}.{:02}", n / 6000 % 60, n / 100 % 60, n % 100);
    if n >= 360000 {
        format!("{:02}:{short}", n / 360000)
    } else {
        short
    }
}
pub fn parse_time(s: &str) -> Option<f64> {
    let mut total = 0.;
    let s = s.trim().replace(',', ".");
    let parts: Vec<_> = s.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    for (i, t) in parts.iter().enumerate() {
        if t.is_empty()
            || !t
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' && i + 1 == parts.len())
        {
            return None;
        }
        let n: f64 = t.parse().ok()?;
        if !n.is_finite() || i > 0 && n >= 60. {
            return None;
        }
        total = total * 60. + n;
    }
    Some(total)
}

/// Move one marker, preserving a minimum 10 ms selection and the exact endpoint.
pub fn marker(first: bool, t: f64, other: f64, max: f64) -> f64 {
    let value = (t * 100.).round() / 100.;
    if first {
        value.max(0.).min(other - 0.01)
    } else if value >= max - 0.005 {
        max
    } else {
        value.max(other + 0.01).min(max)
    }
}
