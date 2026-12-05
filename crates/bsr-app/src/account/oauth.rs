use std::time::Duration;

use serde::Deserialize;

use super::http::{Body, HttpRequest, HttpResponse, Method};
use crate::net::json;

pub(crate) const CLIENT_ID: &str = "beatleader-replays";
const SCOPES: &str = "profile account offline_access";
const AUTHORIZE_URL: &str = "https://api.beatleader.com/oauth2/authorize";
const TOKEN_URL: &str = "https://api.beatleader.com/oauth2/token";
const REVOKE_URL: &str = "https://api.beatleader.com/oauth2/revoke";
const DEFAULT_LIFETIME: Duration = Duration::from_secs(3600);

pub(crate) struct Authorization<'a> {
    pub(crate) redirect_uri: &'a str,
    pub(crate) state: &'a str,
    pub(crate) challenge: &'a str,
    /// prompt=login: the website asks for the account again.
    pub(crate) switch_account: bool,
}

impl Authorization<'_> {
    pub(crate) fn url(&self) -> String {
        let mut url = url::Url::parse(AUTHORIZE_URL).expect("the authorize URL");
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", CLIENT_ID)
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", self.redirect_uri)
                .append_pair("scope", SCOPES)
                .append_pair("state", self.state)
                .append_pair("code_challenge", self.challenge)
                .append_pair("code_challenge_method", "S256");
            if self.switch_account {
                query.append_pair("prompt", "login");
            }
        }
        url.into()
    }
}

pub(crate) fn exchange_request(code: &str, redirect_uri: &str, verifier: &str) -> HttpRequest {
    HttpRequest::new(
        Method::Post,
        TOKEN_URL,
        Some(Body::form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", CLIENT_ID),
            ("code_verifier", verifier),
        ])),
    )
}

pub(crate) fn refresh_request(refresh_token: &str) -> HttpRequest {
    HttpRequest::new(
        Method::Post,
        TOKEN_URL,
        Some(Body::form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", CLIENT_ID),
        ])),
    )
}

pub(crate) fn revoke_request(refresh_token: &str) -> HttpRequest {
    HttpRequest::new(
        Method::Post,
        REVOKE_URL,
        Some(Body::form(&[
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", CLIENT_ID),
        ])),
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TokenReply {
    #[serde(deserialize_with = "json::string")]
    access_token: String,
    #[serde(deserialize_with = "json::string")]
    token_type: String,
    #[serde(deserialize_with = "json::opt_number")]
    expires_in: Option<f64>,
    #[serde(deserialize_with = "json::opt_string")]
    refresh_token: Option<String>,
    #[serde(deserialize_with = "json::string")]
    error: String,
    #[serde(deserialize_with = "json::string")]
    error_description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TokenSet {
    pub(crate) access_token: String,
    pub(crate) expires_in: Duration,
    /// None: the old refresh token stays.
    pub(crate) refresh_token: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum OAuthError {
    /// The grant is gone: revoked, expired, or the user signed out on the website.
    InvalidGrant(String),
    Refused {
        status: u16,
        code: String,
        description: String,
    },
    Malformed(u16),
}

impl std::fmt::Display for OAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OAuthError::InvalidGrant(description) if !description.is_empty() => {
                write!(f, "invalid_grant: {description}")
            }
            OAuthError::InvalidGrant(_) => f.write_str("invalid_grant"),
            OAuthError::Refused {
                status,
                code,
                description,
            } if description.is_empty() => write!(f, "{status} {code}"),
            OAuthError::Refused {
                status,
                code,
                description,
            } => write!(f, "{status} {code}: {description}"),
            OAuthError::Malformed(status) => write!(f, "{status}: not a token answer"),
        }
    }
}

pub(crate) fn token_result(response: &HttpResponse) -> Result<TokenSet, OAuthError> {
    let reply: TokenReply = json::parse(&response.body).unwrap_or_default();
    let bearer = reply.token_type.eq_ignore_ascii_case("bearer");
    if response.is_success() && bearer && !reply.access_token.is_empty() {
        return Ok(TokenSet {
            access_token: reply.access_token,
            expires_in: reply
                .expires_in
                .filter(|s| s.is_finite() && *s > 0.0)
                .map_or(DEFAULT_LIFETIME, Duration::from_secs_f64),
            refresh_token: reply.refresh_token.filter(|t| !t.is_empty()),
        });
    }
    Err(match reply.error.as_str() {
        "invalid_grant" => OAuthError::InvalidGrant(reply.error_description),
        "" => OAuthError::Malformed(response.status),
        _ => OAuthError::Refused {
            status: response.status,
            code: reply.error,
            description: reply.error_description,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(status: u16, body: &str) -> HttpResponse {
        HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn authorize_url_carries_the_pkce_parameters() {
        let url = Authorization {
            redirect_uri: "http://127.0.0.1:50123/oauth",
            state: "s-1",
            challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            switch_account: false,
        }
        .url();
        assert_eq!(url, "https://api.beatleader.com/oauth2/authorize?client_id=beatleader-replays&response_type=code&redirect_uri=http%3A%2F%2F127.0.0.1%3A50123%2Foauth&scope=profile+account+offline_access&state=s-1&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&code_challenge_method=S256");
        let switch = Authorization {
            redirect_uri: "beatleader-replays://oauth",
            state: "s",
            challenge: "c",
            switch_account: true,
        }
        .url();
        assert!(switch.ends_with("&prompt=login"), "{switch}");
    }

    #[test]
    fn token_requests_are_forms() {
        let exchange = exchange_request("c o", "beatleader-replays://oauth", "v");
        assert_eq!(exchange.method, Method::Post);
        assert_eq!(exchange.url, "https://api.beatleader.com/oauth2/token");
        let body = exchange.body.unwrap();
        assert_eq!(body.content_type, "application/x-www-form-urlencoded");
        assert_eq!(String::from_utf8(body.bytes).unwrap(), "grant_type=authorization_code&code=c+o&redirect_uri=beatleader-replays%3A%2F%2Foauth&client_id=beatleader-replays&code_verifier=v");
        let refresh = String::from_utf8(refresh_request("r/1").body.unwrap().bytes).unwrap();
        assert_eq!(
            refresh,
            "grant_type=refresh_token&refresh_token=r%2F1&client_id=beatleader-replays"
        );
        let revoke = revoke_request("r");
        assert_eq!(revoke.url, "https://api.beatleader.com/oauth2/revoke");
        assert_eq!(
            String::from_utf8(revoke.body.unwrap().bytes).unwrap(),
            "token=r&token_type_hint=refresh_token&client_id=beatleader-replays"
        );
    }

    #[test]
    fn reads_token_answers() {
        let set = token_result(&reply(200, r#"{"access_token":"a","token_type":"Bearer","expires_in":3600,"refresh_token":"r2","scope":"profile account offline_access"}"#)).unwrap();
        assert_eq!(
            set,
            TokenSet {
                access_token: "a".into(),
                expires_in: Duration::from_secs(3600),
                refresh_token: Some("r2".into()),
            }
        );
        let lean =
            token_result(&reply(200, r#"{"access_token":"a","token_type":"bearer"}"#)).unwrap();
        assert_eq!(lean.expires_in, DEFAULT_LIFETIME);
        assert_eq!(lean.refresh_token, None);
        assert_eq!(
            token_result(&reply(200, r#"{"access_token":"a","token_type":"mac"}"#)),
            Err(OAuthError::Malformed(200))
        );
        assert_eq!(
            token_result(&reply(200, "<html>")),
            Err(OAuthError::Malformed(200))
        );
    }

    #[test]
    fn reads_token_errors() {
        let gone = token_result(&reply(
            400,
            r#"{"error":"invalid_grant","error_description":"The refresh token is no longer valid."}"#,
        ));
        assert_eq!(
            gone,
            Err(OAuthError::InvalidGrant(
                "The refresh token is no longer valid.".into()
            ))
        );
        let refused = token_result(&reply(400, r#"{"error":"invalid_client"}"#)).unwrap_err();
        assert_eq!(refused.to_string(), "400 invalid_client");
        assert_eq!(
            token_result(&reply(502, "Bad gateway")),
            Err(OAuthError::Malformed(502))
        );
    }
}
