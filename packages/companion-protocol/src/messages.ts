// NOVA Companion protocol v1. The Rust side (src-tauri/src/companion/protocol.rs)
// mirrors these types; both parse the same fixtures in ../fixtures.

export const PROTOCOL_VERSION = 1;

/** Largest encrypted frame either side accepts (a task result with a screenshot). */
export const MAX_FRAME_BYTES = 4 * 1024 * 1024;
/** Largest frame for everything else. */
export const MAX_SMALL_FRAME_BYTES = 64 * 1024;
export const MAX_TASK_CHARS = 4000;

// ---------------------------------------------------------------------------
// Handshake and pairing (plain JSON text frames; keys are base64url)
// ---------------------------------------------------------------------------

export interface Hello {
  type: "hello";
  v: number;
  deviceId: string;
  ephPub: string;
  nonce: string;
}

export interface Welcome {
  type: "welcome";
  v: number;
  pcId: string;
  ephPub: string;
  nonce: string;
}

/** `box` holds a sealed `PairDetails`. */
export interface PairRequest {
  type: "pair.request";
  v: number;
  ephPub: string;
  box: string;
}

export interface PairDetails {
  deviceName: string;
  platform: "android" | "ios";
  devicePub: string;
  approvalKey: string;
}

/** `box` holds a sealed `{ deviceId }`. */
export interface PairAccepted {
  type: "pair.accepted";
  box: string;
}

export interface PairRejected {
  type: "pair.rejected";
  reason: "expired" | "declined" | "used" | "busy" | "invalid";
}

export type Handshake = Hello | Welcome | PairRequest | PairAccepted | PairRejected;

/** What the QR code on the PC carries. */
export interface PairingCode {
  pcId: string;
  pcPub: string;
  secret: string;
  hosts: string[];
  expiresAt: number;
}

// ---------------------------------------------------------------------------
// Encrypted messages
// ---------------------------------------------------------------------------

export type Schedule = { kind: "now" } | { kind: "whenOnline" } | { kind: "at"; date: string; time: string };

export type Tier = "free" | "approve" | "never";
export type Risk = "safe" | "confirm" | "high";
export type TaskState = "queued" | "scheduled" | "running" | "done" | "failed" | "cancelled" | "missed";
export type AgentState = "thinking" | "searching" | "analyzingScreen" | "executing" | "completed" | "error";

interface Base {
  id: string;
  ts: number;
}

export interface TaskCreate extends Base {
  type: "task.create";
  text: string;
  voice: boolean;
  wantScreenshot: boolean;
  schedule: Schedule;
}

export interface TaskCancel extends Base {
  type: "task.cancel";
  taskId: string;
}

export interface ApprovalAnswer extends Base {
  type: "approval.answer";
  requestId: string;
  approved: boolean;
  /** base64url HMAC-SHA256(approvalKey, `${requestId}|approve|${expiresAt}`); only with `approved`. */
  proof?: string;
}

export interface StatusGet extends Base {
  type: "status.get";
}

export interface NoticesGet extends Base {
  type: "notices.get";
}

export interface NoticesAck extends Base {
  type: "notices.ack";
  ids: string[];
}

export interface TasksList extends Base {
  type: "tasks.list";
}

/** A notification on the phone, forwarded to Nova Island (1.12). Nothing of it is stored on the PC. */
export interface PhoneNotification extends Base {
  type: "phone.notification";
  /** The phone's own key for it, to replace an update of the same notification. */
  notifId: string;
  /** Android package, e.g. "com.whatsapp". */
  app: string;
  appName: string;
  /** Empty when the phone sends only the app's name (its privacy setting). */
  title: string;
  text: string;
  /** The app's icon as base64 PNG or WebP, at most 16 000 characters; null to save room. The PC shows nothing else. */
  icon: string | null;
  posted: number;
}

export type CallState = "ringing" | "active" | "ended";

/** A phone call, shown on Nova Island. `canAnswer`/`canDecline` say what the phone can really do. */
export interface PhoneCall extends Base {
  type: "phone.call";
  callId: string;
  state: CallState;
  name: string | null;
  number: string | null;
  /** The caller's picture as base64 PNG or JPEG, at most 24 KB. */
  photo: string | null;
  canAnswer: boolean;
  canDecline: boolean;
}

/** Remote PC control (1.12.2). */
export type PowerAction = "shutdown" | "restart" | "status" | "abort";

/**
 * Shut down, restart, ask whether the PC is on, or call off a shutdown. Goes over the local
 * connection, or sealed through the relay when the phone is away (remote.ts).
 */
export interface PowerCommand extends Base {
  type: "power.command";
  action: PowerAction;
  /** base64url HMAC-SHA256(approvalKey, `${id}|power|${action}|${ts}`): shutdown and restart, when the PC asks for it. */
  proof?: string;
}

/**
 * How NOVA asks before it acts on a task from this phone (1.13.4), like the PC's own modes:
 * "manual" asks for every change, "balanced" only for what sends, deletes, ends, types or
 * shuts down, "auto" asks for nothing but PowerShell, shutdown and restart.
 */
export type ApprovalMode = "manual" | "balanced" | "auto";

/** Sets this phone's mode on the PC. The PC answers with `mode.config`. */
export interface ModeSet extends Base {
  type: "mode.set";
  mode: ApprovalMode;
  /** base64url HMAC-SHA256(approvalKey, `${id}|mode|${mode}|${ts}`): always, the fingerprint confirms the change. */
  proof: string;
}

export type PhoneMessage = TaskCreate | TaskCancel | ApprovalAnswer | StatusGet | NoticesGet | NoticesAck | TasksList | PhoneNotification | PhoneCall | PowerCommand | ModeSet;

/** Largest picture a phone may attach to a notification or call (base64 characters). */
export const MAX_ICON_CHARS = 16_000;
export const MAX_PHOTO_CHARS = 24_000;

export interface Media {
  title: string;
  artist: string;
  playing: boolean;
}

export interface Status extends Base {
  type: "status";
  pcName: string;
  busy: boolean;
  aiReady: boolean;
  inGame: boolean;
  media: Media | null;
  pendingApprovals: number;
  activeTasks: number;
}

export type TaskEventBody =
  | { kind: "accepted"; state: TaskState; runAt?: string }
  | { kind: "status"; state: AgentState; detail?: string }
  | { kind: "text"; text: string }
  | { kind: "toolStarted"; toolId: string; title: string; tier: Tier }
  | { kind: "toolFinished"; toolId: string; ok: boolean; summary: string };

export interface TaskEvent extends Base {
  type: "task.event";
  taskId: string;
  event: TaskEventBody;
}

export interface Screenshot {
  mime: "image/png" | "image/jpeg";
  width: number;
  height: number;
  data: string;
}

export interface TaskResult extends Base {
  type: "task.result";
  taskId: string;
  ok: boolean;
  text: string;
  /** The main display. */
  screenshot: Screenshot | null;
  error: string | null;
  /** The other displays, in order (1.13.4); left out when there are none. */
  moreScreenshots?: Screenshot[];
}

/** The other displays a task result carries at most. */
export const MAX_MORE_SCREENSHOTS = 3;

export interface ApprovalRequest extends Base {
  type: "approval.request";
  requestId: string;
  taskId: string;
  title: string;
  detail: string | null;
  risk: Risk;
  expiresAt: number;
}

export interface ApprovalClosed extends Base {
  type: "approval.closed";
  requestId: string;
  outcome: "approved" | "declined" | "expired" | "cancelled";
}

export type NoticeKind = "watch" | "taskDone" | "taskFailed" | "taskMissed" | "checkStopped";

export interface Notice {
  id: string;
  kind: NoticeKind;
  text: string;
  taskId: string | null;
  ts: number;
}

export interface Notices extends Base {
  type: "notices";
  items: Notice[];
}

export interface TaskSummary {
  taskId: string;
  text: string;
  state: TaskState;
  /** "YYYY-MM-DD HH:MM" for scheduled tasks. */
  runAt: string | null;
  createdAt: number;
}

export interface Tasks extends Base {
  type: "tasks";
  items: TaskSummary[];
}

export interface ErrorMessage extends Base {
  type: "error";
  code: "invalid" | "busy" | "unknownTask" | "unknownRequest" | "expired" | "badProof" | "notAllowed";
  message: string;
  replyTo: string | null;
}

export interface DeviceRevoked extends Base {
  type: "device.revoked";
}

/** Answer or decline a ringing call, clicked on Nova Island. */
export interface CallAction extends Base {
  type: "call.action";
  callId: string;
  action: "accept" | "decline";
}

/** What the PC is doing about its power. */
export type PowerState = "online" | "stopping" | "restarting";

/** The PC's answer to a `power.command`. `ok` only once Windows really took the order. */
export interface PowerResult extends Base {
  type: "power.result";
  replyTo: string;
  action: PowerAction;
  ok: boolean;
  state: PowerState;
  /** A German sentence for the phone. */
  message: string;
  /** Seconds since Windows started. */
  uptime: number;
  /** Seconds until Windows shuts down or restarts; 0 when nothing is planned. */
  graceSeconds: number;
  pcName: string;
}

export interface WakeInfo {
  /** The network card's address, "AA:BB:CC:DD:EE:FF". */
  mac: string;
  /** Where the magic packet goes in the home network, e.g. "192.168.178.255". */
  broadcast: string[];
}

/** How the phone reaches this PC for remote control; sent after every connect. */
export interface RemoteConfig extends Base {
  type: "remote.config";
  /** Remote control is on at the PC. */
  enabled: boolean;
  /** The relay's https address when the PC is reachable from outside the home network. */
  relay: string | null;
  /** The relay key's id this PC listens on. */
  mailbox: string | null;
  wake: WakeInfo | null;
  /** Shutdown and restart need the fingerprint (`proof`). */
  needsProof: boolean;
}

/** This phone's approval mode as the PC keeps it; sent after every connect and after `mode.set`. */
export interface ModeConfig extends Base {
  type: "mode.config";
  mode: ApprovalMode;
  /** The `mode.set` this answers, or null when the PC sends it by itself. */
  replyTo: string | null;
}

export type DesignMaterial = "glass" | "frost" | "black";
export type DesignMotion = "springy" | "soft" | "minimal";

/**
 * How NOVA looks on the PC (2.0), for phones that want to look the same: sent after every
 * connect and whenever it changes. Only colours and numbers, never a picture or a path.
 * Older phones don't know the type and drop it; older PCs never send it.
 */
export interface DesignConfig extends Base {
  type: "design.config";
  /** "#rrggbb", lower case. */
  accent: string;
  material: DesignMaterial;
  /** Corners in percent of NOVA's own, 60 to 150. */
  corners: number;
  motion: DesignMotion;
  /** The background's colours, 2 to 4; empty when the PC shows its wallpaper or an own picture. */
  backdrop: string[];
  glassTint: string | null;
  /** How dense the glass is, 0 to 100. */
  glassOpacity: number;
}

export type PcMessage =
  | Status
  | TaskEvent
  | TaskResult
  | ApprovalRequest
  | ApprovalClosed
  | Notices
  | Tasks
  | ErrorMessage
  | DeviceRevoked
  | CallAction
  | PowerResult
  | RemoteConfig
  | ModeConfig
  | DesignConfig;
