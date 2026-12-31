// Link v2 wire-contract types for clients.
// `protocol/frames.md` is the source of truth; keep this file in sync.

export const LINK_VERSION = 2;
export const MAX_DIRECT_ENDPOINTS = 4;
export const OFFER_TTL_SECONDS = 300;

type Envelope = { v: typeof LINK_VERSION };
export type Transport = "relay" | "direct";
export type Role = "host" | "mobile";

export type Hello =
  | { role: Role; device_id: string; public_key: string; name?: string; token?: never }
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
  | "device_conflict"
  | "peer_offline"
  | "rate_limited"
  | "push_unavailable"
  | "internal";

// The relay forwards both envelopes unchanged. Both carry reliable bytes: `data` holds
// Noise transport ciphertext and is never droppable on the wire.
type Forwarded =
  | { type: "pair_handshake"; pairing_id: string; payload: string }
  | {
      type: "data";
      pairing_id: string;
      payload: string;
      /** @deprecated Legacy hint. Omit when sending; receivers and the relay ignore it. */
      droppable?: boolean;
    };

export type RelayRequest = Envelope &
  (
    | ({ type: "hello" } & Hello)
    | { type: "offer_register"; pairing_id: string; code: string; expires_at: number }
    | { type: "pair_claim"; code: string }
    | { type: "pair_confirm"; pairing_id: string }
    | { type: "pair_list" }
    | { type: "splice"; pairing_id: string }
    | { type: "unpair"; pairing_id: string }
    | { type: "device_revoke" }
    | { type: "push_register"; push_token: string }
    | { type: "push_request"; pairing_id: string }
    | Forwarded
  );

export type RelayResponse = Envelope &
  (
    | { type: "welcome"; device_id: string; role: Role; push: boolean; token?: string }
    | { type: "offer_registered"; pairing_id: string; expires_at: number }
    | ({ type: "pair_status" } & Pairing)
    | { type: "pairs"; pairs: Pairing[] }
    | { type: "splice_status"; pairing_id: string; online: boolean }
    | { type: "unpaired"; pairing_id: string }
    | { type: "push_registered" }
    | { type: "push_result"; pairing_id: string; sent: boolean }
    | { type: "error"; error: ErrorCode; pairing_id?: string }
    | Forwarded
  );

export type DirectMode = "pair" | "resume";

// Direct transport frames carry the same Noise handshake and ciphertext as relay frames.
export type DirectRequest = Envelope &
  (
    | { type: "hello"; host_id: string; pairing_id: string; mode: DirectMode }
    | { type: "pair_claim"; code: string; phone_id: string; public_key: string }
    | { type: "handshake"; payload: string }
    | { type: "data"; payload: string }
    | { type: "error"; error: ErrorCode }
  );

export type DirectResponse = Envelope &
  (
    | { type: "hello"; host_id: string; pairing_id: string; mode: DirectMode }
    | { type: "handshake"; payload: string }
    | { type: "data"; payload: string }
    | { type: "error"; error: ErrorCode }
  );

// Parsed `peno://pair?v=2` query. The URL form is specified in protocol/frames.md.
export type PairInvite = {
  host: string;
  key: string;
  pairing: string;
  code: string;
  secret: string;
  relay?: string;
  direct: string[];
};

// Link v2 application frames, never part of the relay or direct envelopes.
export const MAX_PROMPT_BYTES = 16 * 1024;
export const MAX_FRAME_BYTES = 60 * 1024;
export const MAX_ATTACHMENTS = 8;
export const MAX_ATTACHMENT_BYTES = 10 * 1024 * 1024;
export const ATTACHMENT_CHUNK_BYTES = 24 * 1024;

export type AttachmentMeta = { id: number; name: string; mime: string; size: number; sha256: string };
export type PhoneFrame =
  | { type: "device_info"; name: string; model?: string; os?: string; os_version?: string }
  | { type: "set_device_name"; name?: string | null }
  | { type: "unpair" }
  | { type: "attachment_start"; meta: AttachmentMeta; total: number }
  | { type: "attachment_chunk"; id: number; index: number; total: number; data: string }
  | { type: "ping"; id: number }
  | { type: "latency_report"; rtt_ms: number }
  | { type: "pairing_status"; relay_bound: boolean };

// Host-to-phone frames that are not view updates.
export type HostEvent = { type: "pong"; id: number } | { type: "host_name"; name: string };

// Any application frame sent from the host to the phone.
export type HostOut = HostEvent | Update;

export type Query = { id: number; command: Command };

export type Command =
  | { type: "list" }
  | { type: "workspaces" }
  | { type: "select_workspace"; workspace: number }
  | { type: "rename_workspace"; workspace: number; name?: string | null }
  | { type: "set_workspace_icon"; workspace: number; icon?: string | null }
  | { type: "set_workspace_icon_image"; workspace: number; attachment: AttachmentMeta }
  | { type: "refresh_workspace_icon"; workspace: number }
  | { type: "load_workspace_icon"; workspace: number; hash: string }
  | { type: "remove_workspace"; workspace: number }
  | { type: "open"; session: number }
  | { type: "new"; agent?: string | null; workspace?: number | null }
  | { type: "send"; session: number; text: string; picked_skill?: string | null }
  | { type: "send_attachments"; session: number; text?: string; attachments: AttachmentMeta[] }
  | { type: "stop"; session: number }
  | { type: "withdraw_queued"; session: number; id: number }
  | { type: "remove_queued"; session: number; id: number }
  | { type: "promote_queued"; session: number; id: number }
  | { type: "resume_queue"; session: number }
  | { type: "respond"; session: number; request_id: string; decision: Decision }
  | { type: "history"; session: number; before: number }
  | { type: "skills"; session: number; offset: number }
  | { type: "rename"; session: number; title: string }
  | { type: "delete"; session: number }
  | { type: "pin"; session: number; pinned: boolean }
  | { type: "archive"; session: number; archived: boolean }
  | { type: "set_model"; session: number; id: string; provider?: string | null }
  | { type: "set_effort"; session: number; effort?: string | null }
  | { type: "set_permission_mode"; session: number; mode: string }
  | { type: "refresh_models"; session: number; force?: boolean }
  | { type: "quotas" }
  | { type: "refresh_quotas"; provider?: string };

// A zero reply indicates an unsolicited change to the current view.
export type HostFrame = Query | PhoneFrame;
export type Update = { reply: number; view: View };

export type View =
  | {
      type: "workspaces";
      active: number;
      workspaces: Workspace[];
      agent: string | null;
      agents: AgentOption[];
      capabilities: Capabilities;
      more: boolean;
    }
  | {
      type: "sessions";
      workspace: string;
      /** Number of open desktop workspaces; omitted on the wire when 0 (defaults to 0). */
      workspace_count?: number;
      agent: string | null;
      agents: AgentOption[];
      sessions: Session[];
      truncated: boolean;
      capabilities: Capabilities;
    }
  | {
      type: "conversation";
      session: Session;
      messages: Message[];
      interaction: Interaction | null;
      queued: QueuedPrompt[];
      queue_paused?: boolean;
      can_steer?: boolean;
      steering_id?: number;
      steer_interrupts?: boolean;
      controls: SessionControls;
      has_more: boolean;
      truncated: boolean;
      capabilities: Capabilities;
    }
  | { type: "queued_draft"; session: number; id: number; text: string }
  | {
      type: "history";
      session: number;
      messages: Message[];
      has_more: boolean;
      truncated: boolean;
    }
  | { type: "skills"; session: number; options: SlashOption[]; has_more: boolean }
  | {
      type: "usage";
      quotas: ProviderQuota[];
      capabilities: Capabilities;
    }
  | { type: "workspace_icon"; workspace: number; hash: string; mime: string; data: string }
  | { type: "error"; reason: Problem };

export type QuotaStatus = "loading" | "ready" | "error";

export type QuotaWindow = {
  id: string;
  label?: string;
  used_percent?: number;
  used?: number;
  limit?: number;
  remaining?: number;
  unit?: string;
  resets_at_ms?: number;
};

export type QuotaError =
  | { code: "not_signed_in" }
  | { code: "unauthorized" }
  | { code: "no_subscription" }
  | { code: "unsupported_plan"; plan_id: string }
  | { code: "rate_limited"; retry_after_ms?: number }
  | { code: "http"; status: number }
  | { code: "timeout" }
  | { code: "network" }
  | { code: "invalid_response" };

export type ProviderQuota = {
  provider: string;
  account?: string;
  plan?: string;
  status?: QuotaStatus;
  windows?: QuotaWindow[];
  error?: QuotaError;
  updated_at_ms?: number;
  retry_after_ms?: number;
};

export type SlashOption = {
  token: string;
  description: string;
  group: "local" | "agent" | "skill";
  local: boolean;
};

export type QueuedPrompt = { id: number; text: string; attachment_count?: number };

export type Capabilities = {
  stop: boolean;
  approvals: boolean;
  allow_always: boolean;
  queue: boolean;
  queue_actions?: boolean;
  controls: boolean;
  manage: boolean;
  attachments?: boolean;
  skills?: boolean;
  quotas?: boolean;
  latency?: boolean;
  device_name?: boolean;
};

export type WorkspaceIcon =
  | { kind: "builtin"; id: string }
  | { kind: "image"; hash: string };

export type Workspace = {
  id: number;
  name: string;
  icon?: WorkspaceIcon;
  sessions: Session[];
  truncated: boolean;
};

export type AgentOption = { id: string; name: string };

export type ModelOption = { id: string; provider: string | null; name: string; credit_multiplier?: string | null };

export type EffortOption = { id: string; name: string };

export type SessionControls = {
  model: ModelOption | null;
  models: ModelOption[];
  effort: string | null;
  effort_options: EffortOption[];
  allow_default_effort: boolean;
  permission_mode: string;
  permission_modes: string[];
};

export type Interaction = {
  type: "approval";
  request_id: string;
  tool: string;
  summary: string;
};

export type Decision = "allow_once" | "allow_always" | "deny";

export type Session = {
  id: number;
  title: string;
  agent: string;
  agent_id?: string;
  status: Status;
  writable: boolean;
  pinned: boolean;
  updated_at_ms?: number;
  last_message?: string;
  draft?: boolean;
};

export type Status = "loading" | "idle" | "running" | "approval";
export type Message =
  | { type: "user"; id: number; text: string; thumbnails?: string[] }
  | { type: "assistant"; id: number; text: string; streaming: boolean }
  | { type: "thinking"; id: number; text: string; streaming: boolean; duration_ms: number | null }
  | {
      type: "tool";
      id: number;
      name: string;
      summary: string;
      status: ToolStatus;
      output: string | null;
    }
  | { type: "notice"; id: number; text: string; tone: NoticeTone };

export type ToolStatus =
  | "running"
  | "awaiting_permission"
  | "denied"
  | "done"
  | "failed"
  | "interrupted";
export type NoticeTone = "info" | "warning" | "error";
export type Problem =
  | "missing"
  | "read_only"
  | "busy"
  | "invalid_prompt"
  | "no_agent"
  | "stale"
  | "unavailable";
