// Wire-contract types for the mobile client.
// `protocol/frames.md` is the source of truth; keep this file in sync.

export const PROTOCOL_VERSION = 1;

type Envelope = { v: typeof PROTOCOL_VERSION };
export type Role = "host" | "mobile";

export type Hello =
  | { role: Role; public_key: string; name?: string; device_id?: never; token?: never }
  | { device_id: string; token: string; role?: never; public_key?: never; name?: never };

export type Pairing = {
  pairing_id: string;
  peer_id: string;
  public_key: string;
  confirmed: boolean;
} & (
  | { state: "pending"; expires_at: number }
  | { state: "active"; expires_at?: never }
);

export type ErrorCode =
  | "unsupported_version"
  | "bad_frame"
  | "unauthorized"
  | "forbidden"
  | "invalid_code"
  | "invalid_pairing"
  | "peer_offline"
  | "rate_limited"
  | "push_unavailable"
  | "internal";

// The relay forwards both envelopes unchanged. Only data may be droppable.
type Forwarded =
  | { type: "pair_handshake"; pairing_id: string; payload: string }
  | { type: "data"; pairing_id: string; payload: string; droppable?: boolean };

export type RelayRequest = Envelope & (
  | ({ type: "hello" } & Hello)
  | { type: "pair_register" }
  | { type: "pair_claim"; code: string }
  | { type: "pair_list" }
  | { type: "pair_confirm"; pairing_id: string }
  | { type: "splice"; pairing_id: string }
  | { type: "unpair"; pairing_id: string }
  | { type: "device_revoke" }
  | { type: "push_register"; push_token: string }
  | { type: "push_request"; pairing_id: string }
  | Forwarded
);

export type RelayResponse = Envelope & (
  | { type: "welcome"; device_id: string; role: Role; push: boolean; token?: string }
  | { type: "pair_code"; code: string; expires_at: number }
  | ({ type: "pair_status" } & Pairing)
  | { type: "pairs"; pairs: Pairing[] }
  | { type: "splice_status"; pairing_id: string; online: boolean }
  | { type: "unpaired"; pairing_id: string }
  | { type: "push_registered" }
  | { type: "push_result"; pairing_id: string; sent: boolean }
  | { type: "error"; error: ErrorCode; pairing_id?: string }
  | Forwarded
);
