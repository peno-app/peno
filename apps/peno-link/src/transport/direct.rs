//! LAN direct transport v2 frame encoding and WebSocket I/O.

use futures_util::{SinkExt, StreamExt};
use peno_protocol::link::{DirectClientFrame, DirectHostFrame, DirectRequest, DirectResponse};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, accept_hdr_async_with_config, connect_async_with_config,
    tungstenite::{
        Error, Message,
        handshake::server::{ErrorResponse, Request as UpgradeRequest},
        http::StatusCode,
        protocol::WebSocketConfig,
    },
};

use crate::transport::failure_for_error;
use crate::{Failure, endpoint};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub fn encode_request(frame: &DirectRequest) -> Result<String, serde_json::Error> {
    serde_json::to_string(frame)
}

pub fn decode_request(text: &str) -> Result<DirectRequest, serde_json::Error> {
    serde_json::from_str(text)
}

pub fn encode_response(frame: &DirectResponse) -> Result<String, serde_json::Error> {
    serde_json::to_string(frame)
}

pub fn decode_response(text: &str) -> Result<DirectResponse, serde_json::Error> {
    serde_json::from_str(text)
}

/// One upgraded WebSocket on the direct LAN transport.
pub struct Connection {
    socket: Socket,
}

impl Connection {
    pub async fn connect(url: &str) -> Result<Self, Failure> {
        let url = endpoint::normalize_direct(url).map_err(|_| Failure::Address)?;
        let config = config();
        let (socket, _) = connect_async_with_config(&url, Some(config), true)
            .await
            .map_err(transport)?;
        Ok(Self { socket })
    }

    /// Upgrade an accepted TCP connection after rejecting browser origins and
    /// non-contract paths during the WebSocket handshake.
    pub async fn accept(stream: TcpStream) -> Result<Self, Failure> {
        let socket = accept_hdr_async_with_config(
            MaybeTlsStream::Plain(stream),
            |request: &UpgradeRequest, response| {
                let path_ok = request.uri().path() == endpoint::DIRECT_PATH
                    && request.uri().query().is_none()
                    && request.headers().get("origin").is_none();
                if !path_ok {
                    let mut error = ErrorResponse::new(Some("forbidden".into()));
                    *error.status_mut() = StatusCode::FORBIDDEN;
                    return Err(error);
                }
                Ok(response)
            },
            Some(config()),
        )
        .await
        .map_err(transport)?;
        Ok(Self { socket })
    }

    pub async fn send_client(&mut self, frame: DirectClientFrame) -> Result<(), Failure> {
        let text = encode_request(&DirectRequest::new(frame)).map_err(|_| Failure::Protocol)?;
        self.send_text(text).await
    }

    pub async fn recv_host(&mut self) -> Result<DirectHostFrame, Failure> {
        let text = self.recv_text().await?;
        let frame = decode_response(&text).map_err(|_| Failure::Protocol)?;
        match frame.frame {
            DirectHostFrame::Error { error } => Err(failure_for_error(error)),
            other => Ok(other),
        }
    }

    pub async fn send_host(&mut self, frame: DirectHostFrame) -> Result<(), Failure> {
        let text = encode_response(&DirectResponse::new(frame)).map_err(|_| Failure::Protocol)?;
        self.send_text(text).await
    }

    pub async fn recv_client(&mut self) -> Result<DirectClientFrame, Failure> {
        let text = self.recv_text().await?;
        let frame = decode_request(&text).map_err(|_| Failure::Protocol)?;
        match frame.frame {
            DirectClientFrame::Error { error } => Err(failure_for_error(error)),
            other => Ok(other),
        }
    }

    pub async fn close(&mut self) {
        let _ = self.socket.close(None).await;
    }

    async fn send_text(&mut self, text: String) -> Result<(), Failure> {
        self.socket
            .send(Message::Text(text.into()))
            .await
            .map_err(transport)
    }

    async fn recv_text(&mut self) -> Result<String, Failure> {
        loop {
            let message = self
                .socket
                .next()
                .await
                .ok_or(Failure::Transport)?
                .map_err(transport)?;
            match message {
                Message::Text(text) => return Ok(text.to_string()),
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Close(_) => return Err(Failure::Transport),
                _ => return Err(Failure::Protocol),
            }
        }
    }
}

fn config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(256 << 10))
        .max_frame_size(Some(256 << 10))
}

fn transport(error: Error) -> Failure {
    match error {
        Error::Http(response) if response.status() == 429 => Failure::RateLimited,
        Error::Http(response) if response.status() == 403 => Failure::Rejected,
        Error::Tls(_) => Failure::Tls,
        _ => Failure::Transport,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peno_protocol::link::DirectMode;

    #[test]
    fn hello_round_trips_in_both_directions() {
        let frame = DirectRequest::new(DirectClientFrame::Hello {
            host_id: "host_01".into(),
            pairing_id: "pair_01".into(),
            mode: DirectMode::Resume,
        });
        let encoded = encode_request(&frame).unwrap();
        assert_eq!(decode_request(&encoded).unwrap(), frame);
        assert!(decode_response(&encoded).is_ok());
    }

    #[test]
    fn pair_claim_is_client_only_and_frames_stay_strict() {
        let claim = r#"{"v":2,"type":"pair_claim","code":"cde0123456789abcdef0123456789ab","phone_id":"mobile_01","public_key":"ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8"}"#;
        assert!(decode_request(claim).is_ok());
        assert!(decode_response(claim).is_err());
        for invalid in [
            r#"{"v":1,"type":"data","payload":"YQ"}"#,
            r#"{"v":2,"type":"hello","host_id":"host_01","pairing_id":"pair_01","mode":"connect"}"#,
            r#"{"v":2,"type":"data","payload":"YQ","extra":true}"#,
            r#"{"v":2,"type":"error","error":"unknown"}"#,
        ] {
            assert!(decode_request(invalid).is_err(), "accepted {invalid}");
            assert!(decode_response(invalid).is_err(), "accepted {invalid}");
        }
    }
    async fn raw_upgrade(path: &str, origin: Option<&str>) -> (String, bool) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            Connection::accept(stream).await.is_ok()
        });
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        let origin_line = origin
            .map(|origin| format!("Origin: {origin}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {address}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n{origin_line}\r\n"
        );
        client.write_all(request.as_bytes()).await.unwrap();
        let mut response = vec![0u8; 512];
        let read = client.read(&mut response).await.unwrap();
        let status = String::from_utf8_lossy(&response[..read]).into_owned();
        let accepted = server.await.unwrap();
        (status, accepted)
    }

    #[tokio::test]
    async fn accept_rejects_browser_origins_and_non_contract_paths() {
        for (path, origin) in [
            ("/v2/link", Some("http://evil.example")),
            ("/v2/link", Some("null")),
            ("/other", None),
            ("/v2/link?x=1", None),
            ("/v2/link/", None),
        ] {
            let (status, accepted) = raw_upgrade(path, origin).await;
            assert!(
                status.starts_with("HTTP/1.1 403"),
                "expected forbidden for {path} {origin:?}: {status}"
            );
            assert!(!accepted);
        }
        let (status, accepted) = raw_upgrade("/v2/link", None).await;
        assert!(status.starts_with("HTTP/1.1 101"), "{status}");
        assert!(accepted);
    }
}
