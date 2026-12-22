//! One HTTP/1 exchange per upstream connection. Each request on a
//! persistent client connection goes through the mapper independently.

use super::{mapping, Daemon};
use crate::util::warn;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use percent_encoding::percent_decode_str;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::net::UnixStream;

/// Bound memory for JSON edits. Image transfers and logs stream separately.
const MAX_CREATE: usize = 4 * 1024 * 1024;

type Body = UnsyncBoxBody<Bytes, hyper::Error>;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("invalid Docker API path")]
    Path,
    #[error("expected an uncompressed Docker create request up to {MAX_CREATE} bytes")]
    Body,
    #[error("invalid Docker JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Mapping(#[from] mapping::MappingError),
    #[error("cannot reach Docker: {0}")]
    Connect(#[from] std::io::Error),
    #[error("Docker HTTP exchange failed: {0}")]
    Http(#[from] hyper::Error),
}

impl Error {
    fn response(self) -> Response<Body> {
        let status = match self {
            Self::Connect(_) | Self::Http(_) => StatusCode::BAD_GATEWAY,
            _ => StatusCode::BAD_REQUEST,
        };
        let message = json!({"message": format!("sandpad: {self}")});
        let mut response = Response::new(full(message.to_string().into()));
        *response.status_mut() = status;
        response.headers_mut().insert(
            CONTENT_TYPE,
            hyper::header::HeaderValue::from_static("application/json"),
        );
        response
    }
}

fn full(bytes: Bytes) -> Body {
    Full::new(bytes)
        .map_err(|never| match never {})
        .boxed_unsync()
}

pub(super) async fn serve(stream: UnixStream, daemon: Arc<Daemon>) {
    let service = service_fn(move |request| {
        let daemon = daemon.clone();
        async move {
            Ok::<_, Infallible>(
                forward(request, &daemon)
                    .await
                    .unwrap_or_else(Error::response),
            )
        }
    });
    let connection = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades();
    if let Err(error) = connection.await {
        if !error.is_incomplete_message() {
            warn(format!("Docker client: {error}"));
        }
    }
}

#[derive(Debug, PartialEq)]
enum Create {
    Container,
    Volume,
}

fn create(path: &str) -> Result<Option<Create>, Error> {
    let decoded = percent_decode_str(path)
        .decode_utf8()
        .map_err(|_| Error::Path)?;
    let mut parts = decoded
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .peekable();
    if parts.clone().any(|part| part == "..") {
        return Err(Error::Path);
    }
    if parts.peek().is_some_and(|part| {
        part.strip_prefix('v')
            .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
    }) {
        parts.next();
    }
    match (parts.next(), parts.next(), parts.next()) {
        (Some("containers"), Some("create"), None) => Ok(Some(Create::Container)),
        (Some("volumes"), Some("create"), None) => Ok(Some(Create::Volume)),
        _ => Ok(None),
    }
}

async fn forward(mut request: Request<Incoming>, daemon: &Daemon) -> Result<Response<Body>, Error> {
    let downstream = hyper::upgrade::on(&mut request);
    let (mut parts, incoming) = request.into_parts();
    let route = if parts.method == Method::POST {
        create(parts.uri.path())?
    } else {
        None
    };
    let body = if let Some(route) = route {
        if parts.headers.contains_key(CONTENT_ENCODING) {
            return Err(Error::Body);
        }
        let bytes = Limited::new(incoming, MAX_CREATE)
            .collect()
            .await
            .map_err(|_| Error::Body)?
            .to_bytes();
        let mut value: Value = serde_json::from_slice(&bytes)?;
        match route {
            Create::Container => daemon.mapping.container(&mut value)?,
            Create::Volume => mapping::volume(&mut value)?,
        }
        parts.headers.remove(CONTENT_LENGTH);
        parts.headers.remove(TRANSFER_ENCODING);
        full(serde_json::to_vec(&value)?.into())
    } else {
        incoming.boxed_unsync()
    };
    let socket = UnixStream::connect(&daemon.socket).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(socket)).await?;
    tokio::spawn(async move {
        if let Err(error) = connection.with_upgrades().await {
            if !error.is_incomplete_message() {
                warn(format!("Docker daemon: {error}"));
            }
        }
    });
    let mut response = sender
        .send_request(Request::from_parts(parts, body))
        .await?;
    if response.status() == StatusCode::SWITCHING_PROTOCOLS {
        let upstream = hyper::upgrade::on(&mut response);
        tokio::spawn(async move {
            if let Err(error) = relay(downstream, upstream).await {
                warn(format!("Docker stream: {error}"));
            }
        });
    }
    Ok(response.map(BodyExt::boxed_unsync))
}

async fn relay(
    client: hyper::upgrade::OnUpgrade,
    daemon: hyper::upgrade::OnUpgrade,
) -> Result<(), Error> {
    let mut client = TokioIo::new(client.await?);
    let mut daemon = TokioIo::new(daemon.await?);
    tokio::io::copy_bidirectional(&mut client, &mut daemon).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognize_create_routes() {
        for path in [
            "/containers/create",
            "/v1.53/containers/create",
            "//containers/%63reate/",
        ] {
            assert_eq!(create(path).unwrap(), Some(Create::Container));
        }
        assert_eq!(create("/volumes/create").unwrap(), Some(Create::Volume));
        assert_eq!(create("/v1.51/containers/id/start").unwrap(), None);
        assert!(create("/other/%2e%2e/containers/create").is_err());
    }
}
