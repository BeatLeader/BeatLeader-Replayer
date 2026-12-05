#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Body {
    pub(crate) content_type: &'static str,
    pub(crate) bytes: Vec<u8>,
}

impl Body {
    pub(crate) fn form(pairs: &[(&str, &str)]) -> Body {
        let mut form = form_urlencoded::Serializer::new(String::new());
        form.extend_pairs(pairs);
        Body {
            content_type: "application/x-www-form-urlencoded",
            bytes: form.finish().into_bytes(),
        }
    }

    pub(crate) fn json(text: String) -> Body {
        Body {
            content_type: "application/json",
            bytes: text.into_bytes(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HttpRequest {
    pub(crate) method: Method,
    pub(crate) url: String,
    pub(crate) body: Option<Body>,
    pub(crate) bearer: Option<String>,
}

impl HttpRequest {
    pub(crate) fn new(method: Method, url: impl Into<String>, body: Option<Body>) -> HttpRequest {
        HttpRequest {
            method,
            url: url.into(),
            body,
            bearer: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HttpResponse {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
    /// The WWW-Authenticate challenges, as sent.
    pub(crate) challenges: Vec<String>,
}

impl HttpResponse {
    pub(crate) fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The error a Bearer challenge names (RFC 6750 §3): "invalid_token", "insufficient_scope", ...
    pub(crate) fn bearer_error(&self) -> Option<String> {
        self.challenges.iter().find_map(|c| bearer_error_of(c))
    }
}

fn bearer_error_of(challenge: &str) -> Option<String> {
    let challenge = challenge.trim();
    let scheme_end = challenge
        .find(char::is_whitespace)
        .unwrap_or(challenge.len());
    if !challenge[..scheme_end].eq_ignore_ascii_case("bearer") {
        return None;
    }
    let mut rest = challenge[scheme_end..].trim_start();
    while !rest.is_empty() {
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let (value, tail) = match after.strip_prefix('"') {
            Some(quoted) => {
                let end = quoted.find('"')?;
                (&quoted[..end], &quoted[end + 1..])
            }
            None => {
                let end = after.find(',').unwrap_or(after.len());
                (after[..end].trim(), &after[end..])
            }
        };
        if name.trim().eq_ignore_ascii_case("error") {
            return Some(value.to_owned());
        }
        rest = tail.trim_start().trim_start_matches(',').trim_start();
    }
    None
}

/// Err: no answer (the network, a timeout).
pub(crate) trait Transport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn challenged(challenges: &[&str]) -> HttpResponse {
        HttpResponse {
            status: 401,
            challenges: challenges.iter().map(|c| (*c).to_owned()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_bearer_challenges() {
        let error = |c: &[&str]| challenged(c).bearer_error();
        assert_eq!(
            error(&[r#"Bearer error="invalid_token", error_description="The token expired""#]),
            Some("invalid_token".into())
        );
        assert_eq!(
            error(&[
                r#"bearer realm="api", error_description="x, y", error="insufficient_scope", scope="account""#
            ]),
            Some("insufficient_scope".into())
        );
        assert_eq!(
            error(&["Basic realm=\"x\"", "Bearer error=invalid_token"]),
            Some("invalid_token".into())
        );
        assert_eq!(error(&["Bearer"]), None);
        assert_eq!(error(&[r#"Basic error="invalid_token""#]), None);
        assert_eq!(error(&[]), None);
    }
}
