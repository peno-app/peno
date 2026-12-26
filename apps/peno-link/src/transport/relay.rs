//! Relay control v2 frame encoding and WebSocket I/O.

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Error, Message, protocol::WebSocketConfig},
};

use super::failure_for_error;
use crate::{Failure, endpoint};

pub use peno_protocol::link::{
    Envelope, ErrorCode, RelayRequest, RelayResponse, Request, Response,
};

pub(crate) type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub fn encode_request(frame: &RelayRequest) -> Result<String, serde_json::Error> {
    serde_json::to_string(frame)
}

pub fn decode_request(text: &str) -> Result<RelayRequest, serde_json::Error> {
    serde_json::from_str(text)
}

pub fn encode_response(frame: &RelayResponse) -> Result<String, serde_json::Error> {
    serde_json::to_string(frame)
}

pub fn decode_response(text: &str) -> Result<RelayResponse, serde_json::Error> {
    serde_json::from_str(text)
}

pub(crate) async fn connect(relay: &str) -> Result<Socket, Failure> {
    let url = endpoint::normalize_relay(relay).map_err(|_| Failure::Address)?;
    let config = WebSocketConfig::default().max_message_size(Some(256 << 10));
    let (socket, _) = connect_async_with_config(&url, Some(config), true)
        .await
        .map_err(transport)?;
    Ok(socket)
}

pub(crate) async fn send(socket: &mut Socket, frame: RelayRequest) -> Result<(), Failure> {
    let text = encode_request(&frame).map_err(|_| Failure::Protocol)?;
    socket
        .send(Message::Text(text.into()))
        .await
        .map_err(transport)
}

pub(crate) async fn send_request(socket: &mut Socket, frame: Request) -> Result<(), Failure> {
    send(socket, RelayRequest::new(frame)).await
}

pub(crate) async fn read_response(socket: &mut Socket) -> Result<Response, Failure> {
    loop {
        let message = socket
            .next()
            .await
            .ok_or(Failure::Transport)?
            .map_err(transport)?;
        let text = match message {
            Message::Text(text) => text,
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => return Err(Failure::Transport),
            _ => return Err(Failure::Protocol),
        };
        let frame: RelayResponse = decode_response(&text).map_err(|_| Failure::Protocol)?;
        return Ok(frame.frame);
    }
}

pub(crate) async fn read(socket: &mut Socket) -> Result<Response, Failure> {
    match read_response(socket).await? {
        Response::Error { error, .. } => Err(failure_for_error(error)),
        other => Ok(other),
    }
}

fn transport(error: Error) -> Failure {
    match error {
        Error::Http(response) if response.status() == 429 => Failure::RateLimited,
        Error::Tls(_) => Failure::Tls,
        _ => Failure::Transport,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peno_protocol::link::{Data, PairState, Pairing};

    #[test]
    fn request_round_trips_through_the_v2_envelope() {
        let frame = RelayRequest::new(Request::PairList {});
        let encoded = encode_request(&frame).unwrap();
        assert_eq!(encoded, r#"{"v":2,"type":"pair_list"}"#);
        assert_eq!(decode_request(&encoded).unwrap(), frame);
    }

    #[test]
    fn response_preserves_pending_pairing_fields() {
        let frame = RelayResponse::new(Response::PairStatus(Pairing {
            pairing_id: "pair_01".into(),
            peer_id: "mobile_01".into(),
            public_key: "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8".into(),
            confirmed: false,
            state: PairState::Pending {
                expires_at: 1_797_859_560,
            },
        }));
        let encoded = encode_response(&frame).unwrap();
        assert_eq!(decode_response(&encoded).unwrap(), frame);
    }

    #[test]
    fn strict_decoders_reject_v1_null_optionals_and_unknown_fields() {
        for invalid in [
            r#"{"v":1,"type":"pair_list"}"#,
            r#"{"v":2,"type":"data","pairing_id":"pair_01","payload":"YQ","droppable":null}"#,
            r#"{"v":2,"type":"error","error":"unknown"}"#,
            r#"{"v":2,"type":"pair_list","extra":true}"#,
        ] {
            assert!(decode_request(invalid).is_err(), "accepted {invalid}");
            assert!(decode_response(invalid).is_err(), "accepted {invalid}");
        }
        assert!(decode_response(r#"{"v":2,"type":"pair_claim","code":"x"}"#).is_err());
        let flow = RelayRequest::new(Request::Data(Data {
            pairing_id: "pair_01".into(),
            payload: "YQ".into(),
            droppable: Some(true),
        }));
        assert!(decode_request(&encode_request(&flow).unwrap()).is_ok());
        assert_eq!(
            decode_response(r#"{"v":2,"type":"error","error":"device_conflict"}"#)
                .unwrap()
                .frame,
            Response::Error {
                error: ErrorCode::DeviceConflict,
                pairing_id: None,
            }
        );
    }
}
