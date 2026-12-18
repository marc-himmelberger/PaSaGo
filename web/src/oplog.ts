// Client side of the operation log (ADR 0003): sends operations and follows the
// server's log live by long polling (see crates/server/src/oplog.rs). The state is
// derived from the log by the domain code (WASM), never computed here.
import { loadDomain } from "./domain";
import { getSync, type QueuedSendResult, type SyncCenter } from "./sync";

export type VehicleIconId = "duck" | "hedgehog" | "snail" | "frog" | "penguin" | "owl" | "octopus" | "pig";

/** The 8 icons in display order, with the German name (the picture is in vehicleIcons.ts). */
export const VEHICLE_ICONS: { id: VehicleIconId; label: string }[] = [
  { id: "duck", label: "Ente" },
  { id: "hedgehog", label: "Igel" },
  { id: "snail", label: "Schnecke" },
  { id: "frog", label: "Frosch" },
  { id: "penguin", label: "Pinguin" },
  { id: "owl", label: "Eule" },
  { id: "octopus", label: "Oktopus" },
  { id: "pig", label: "Schwein" },
];

export type Vehicle = { id: string; team_name: string; icon: VehicleIconId; members: number[] };
export type HalfStatuses = { left: PieceStatusId; right: PieceStatusId };
export type PieceStatusId = "open" | "collected" | "controlled" | "excluded";
export type PieceTarget = { way: number; index: number; side?: "left" | "right" };
export type CollectionState = {
  vehicles: Vehicle[];
  last_seq: number;
  claims: Record<string, number>;
  /** Pieces that are not Open everywhere, by `way:index`. */
  pieces: Record<string, HalfStatuses>;
  /** Undone actions by id: how many pieces the undo reverted and skipped. */
  undone?: Record<string, { by: string; reverted: number; skipped: number }>;
  /** Redone actions by id of the original action: pieces restored and skipped. */
  redone?: Record<string, { by: string; restored: number; skipped: number }>;
};

/** What an operation does; the same shapes as `domain::oplog::OperationKind`. */
export type OperationKind =
  | { type: "create_vehicle"; team_name: string; icon: VehicleIconId }
  | { type: "join_vehicle"; vehicle_id: string }
  | { type: "leave_vehicle" }
  | { type: "claim_area"; area_id: number }
  | { type: "mark_collected"; pieces: PieceTarget[] }
  | { type: "mark_area"; area_id: number; pieces: PieceTarget[] }
  | { type: "mark_controlled"; pieces: PieceTarget[] }
  | { type: "undo"; target: string }
  | { type: "redo"; target: string };

export type SendResult = { ok: true } | { ok: false; rejected?: string };

export class OperationLog {
  private entries: unknown[] = [];
  private lastSeq = 0;
  private running = false;
  private abort = new AbortController();
  private sync: SyncCenter;
  private unsubscribe: (() => void) | undefined;
  private listeners = new Set<(state: CollectionState) => void>();
  /** Whether the state was derived at least once (late subscribers get it at once). */
  private derived = false;
  state: CollectionState = { vehicles: [], last_seq: 0, claims: {}, pieces: {} };

  /**
   * `author` is the participant's id: with it, operations still waiting in the offline queue
   * show in the state right away (the server's answer replaces them later). Use `getLog`, so
   * all parts of a page share one log and one long poll.
   */
  constructor(
    private token: string,
    private session: () => string,
    private author?: number,
  ) {
    this.sync = getSync(token, session);
  }

  /**
   * Calls `onChange` with every new state (and at once if there is one already). The log
   * follows the server while somebody is subscribed; returns the function that unsubscribes.
   */
  subscribe(onChange: (state: CollectionState) => void): () => void {
    this.listeners.add(onChange);
    if (this.derived) onChange(this.state);
    this.start();
    return () => {
      this.listeners.delete(onChange);
      if (this.listeners.size === 0) this.stop();
    };
  }

  private url(query = ""): string {
    return `/api/collections/${this.token}/operations${query}`;
  }

  private headers() {
    return { "X-Session": this.session(), "Content-Type": "application/json" };
  }

  /** The log entries known so far as JSON (input for the domain's History). */
  entriesJson(): string {
    return JSON.stringify(this.entries);
  }

  private start() {
    if (this.running) return;
    this.running = true;
    this.abort = new AbortController();
    this.unsubscribe = this.sync.onQueueChange(() => void this.recompute());
    void this.follow();
  }

  private stop() {
    this.running = false;
    this.abort.abort();
    this.unsubscribe?.();
  }

  /**
   * Sends an operation through the offline queue (sync.ts). It gets an id once and keeps it
   * for every attempt, which is harmless: the server applies an id only once. Without
   * connection the answer is `{ok: true, queued: true}`; it is sent on reconnection.
   */
  async send(kind: OperationKind): Promise<QueuedSendResult> {
    const result = await this.sync.sendOperation(kind);
    if (result.ok && !result.queued) {
      try {
        await this.pull(0);
      } catch {
        // The log follower catches up.
      }
    }
    return result;
  }

  private async follow() {
    while (this.running) {
      try {
        await this.pull(20);
        this.sync.reportNetwork(true);
      } catch {
        if (!this.running) return;
        this.sync.reportNetwork(false);
        await new Promise((r) => setTimeout(r, 2000));
      }
    }
  }

  /** Fetches entries after the last known one (waiting up to `wait` seconds for news). */
  private async pull(wait: number) {
    const res = await fetch(this.url(`?after=${this.lastSeq}&wait=${wait}`), {
      headers: this.headers(),
      signal: this.abort.signal,
    });
    if (!res.ok) throw new Error(`log ${res.status}`);
    const body: { entries: { seq: number }[] } = await res.json();
    const fresh = body.entries.filter((e) => e.seq > this.lastSeq);
    if (fresh.length === 0) return;
    this.entries.push(...fresh);
    this.lastSeq = fresh[fresh.length - 1].seq;
    await this.recompute();
  }

  /** Derives the state from the log, with the waiting operations on top when the author is known. */
  private async recompute() {
    const domain = await loadDomain();
    const log = JSON.stringify(this.entries);
    this.state = JSON.parse(
      this.author === undefined
        ? domain.deriveState(log)
        : domain.deriveStateWithPending(log, this.sync.queue, this.author),
    );
    this.derived = true;
    for (const listener of [...this.listeners]) listener(this.state);
  }
}

const logs = new Map<string, OperationLog>();

/**
 * The one operation log of a participant on a collection page: every part of the page that
 * needs the state or sends operations shares it, so the server sees a single long poll per
 * client (like `getSync`). `author` is the participant's id.
 */
export function getLog(token: string, session: () => string, author?: number): OperationLog {
  const key = `${token}|${session()}`;
  let log = logs.get(key);
  if (!log) {
    log = new OperationLog(token, session, author);
    logs.set(key, log);
  }
  return log;
}
