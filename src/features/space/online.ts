// TekSpace through the TekConnect server (Dev channel): the same protocol v2, another road.
// A room is relayed by the server, which cannot read it. Identities are the TekConnect account
// fingerprints; the server names accounts, so this keeps the fingerprint ↔ account table.
// What stays on the local network: the board, TekLive, audio, announces and files.
import type { Transport } from "./host";
import type { HostMsg } from "./protocol";

export interface RoomPeer {
  accountId: string;
  fp: string;
}

export interface RoomInfo {
  roomId: string;
  host: boolean;
  hostAccount: string;
  hostFp: string;
  me: string;
  myFp: string;
  members: RoomPeer[];
}

export interface RoomEvent {
  roomId: string;
  kind: "state" | "ready" | "join" | "leave" | "linked" | "msg" | "error";
  state?: "connecting" | "online" | "offline" | "closed";
  reason?: string;
  retryIn?: number;
  accountId?: string;
  fp?: string;
  msg?: Record<string, unknown>;
  members?: RoomPeer[];
}

/** Never relayed: these live on the local network (or need a file or a stream). */
const LAN_ONLY = /^(space\.board|space\.announce|teklive|audio|file)/;

export function relayable(t: unknown): boolean {
  return typeof t === "string" && t.startsWith("space.") && !LAN_ONLY.test(t);
}

/** `send(to, msg)`: `to` is the account (host side) or null (a member writes to the host only). */
export type RoomSend = (to: string | null, msg: Record<string, unknown>) => void;

export class OnlineRoute {
  /** fingerprint → account. */
  private accounts = new Map<string, string>();

  constructor(
    readonly info: RoomInfo,
    private out: RoomSend,
  ) {
    this.accounts.set(info.hostFp, info.hostAccount);
    for (const m of info.members) this.learn(m.fp, m.accountId);
  }

  learn(fp: string | undefined, account: string | undefined) {
    if (fp && account) this.accounts.set(fp, account);
  }

  fpOf(account: string): string | null {
    for (const [fp, a] of this.accounts) if (a === account) return fp;
    return null;
  }

  sendTo(fp: string, msg: HostMsg | Record<string, unknown>) {
    if (!relayable((msg as { t?: unknown }).t)) return;
    const body = msg as Record<string, unknown>;
    if (!this.info.host) return fp === this.info.hostFp ? this.out(null, body) : undefined;
    const account = this.accounts.get(fp);
    if (account) this.out(account, body);
  }

  broadcast(fps: string[], msg: HostMsg | Record<string, unknown>, except?: string) {
    for (const fp of fps) if (fp !== this.info.myFp && fp !== except) this.sendTo(fp, msg);
  }

  /** The host's transport; `players` lists who is in the space. */
  transport(players: () => string[], self: (msg: HostMsg) => void): Transport {
    return {
      send: (fp, msg) => (fp === this.info.myFp ? self(msg) : this.sendTo(fp, msg)),
      broadcast: (msg, except) => {
        self(msg);
        this.broadcast(players(), msg, except);
      },
    };
  }
}
