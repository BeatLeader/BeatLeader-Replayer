use std::io::Read;

use ureq::{Body, RequestBuilder};

use super::shared::{agent, Shared};
use super::MAX_BODY;
use crate::account::{HttpRequest, HttpResponse, Method, Transport};

/// API answers and token replies outside the request pool.
const MAX_LEAN_BODY: u64 = 64 << 20;

fn with_bearer<B>(builder: RequestBuilder<B>, request: &HttpRequest) -> RequestBuilder<B> {
    match &request.bearer {
        Some(token) => builder.header("Authorization", format!("Bearer {token}")),
        None => builder,
    }
}

fn call(
    agent: &ureq::Agent,
    request: &HttpRequest,
) -> Result<ureq::http::Response<Body>, ureq::Error> {
    let url = request.url.as_str();
    let with_body = match request.method {
        Method::Get => return with_bearer(agent.get(url), request).call(),
        Method::Delete if request.body.is_none() => {
            return with_bearer(agent.delete(url), request).call()
        }
        Method::Delete => agent.delete(url).force_send_body(),
        Method::Post => agent.post(url),
        Method::Put => agent.put(url),
        Method::Patch => agent.patch(url),
    };
    let builder = with_bearer(with_body, request);
    match &request.body {
        Some(body) => builder
            .content_type(body.content_type)
            .send(&body.bytes[..]),
        None => builder.send_empty(),
    }
}

fn send_with(
    agent: &ureq::Agent,
    request: &HttpRequest,
    read: impl FnOnce(&mut Body) -> std::io::Result<Vec<u8>>,
) -> Result<HttpResponse, String> {
    let mut response = call(agent, request).map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let challenges = response
        .headers()
        .get_all(ureq::http::header::WWW_AUTHENTICATE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .map(str::to_owned)
        .collect();
    let body = read(response.body_mut()).map_err(|e| e.to_string())?;
    Ok(HttpResponse {
        status,
        body,
        challenges,
    })
}

impl Transport for Shared {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        send_with(&self.agent, request, |body| {
            let mut reader = body.with_config().limit(MAX_BODY).reader();
            if self.throttled() {
                super::fetch::read_paced(self, &mut reader, MAX_BODY as usize)
            } else {
                let mut all = Vec::new();
                reader.read_to_end(&mut all).map(|_| all)
            }
        })
    }
}

pub(crate) struct AgentTransport {
    agent: ureq::Agent,
}

impl AgentTransport {
    pub(crate) fn new() -> AgentTransport {
        AgentTransport { agent: agent() }
    }
}

impl Transport for AgentTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        send_with(&self.agent, request, |body| {
            body.with_config()
                .limit(MAX_LEAN_BODY)
                .read_to_vec()
                .map_err(std::io::Error::other)
        })
    }
}
