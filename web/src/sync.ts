// Offline queue and sync status (PRD FR-38, ADR 0003). Changes (operations) and
// positions that cannot be sent are kept on the device (localStorage) and sent
// automatically on reconnection. What the queue holds, in which order, how
// duplicates merge and how pending operations show in the local view is decided by
// the domain code (WASM, `domain::queue`); this file only stores it and does the
// requests. An operation keeps its id for every attempt, so repeating is harmless.
import { loadDomain } from "./domain";
import type { OperationKind, SendResult } from "./oplog";

/** What the participant sees. Deliberately no number of waiting changes (FR-38). */
export type SyncStatus = "online" | "offline" | "syncing";
export type PositionRefusal = "no_vehicle" | "closed";
/** Operations answer at once when online; `queued` means stored for later sending. */
export type QueuedSendResult = SendResult & {
  queued?: boolean;
  /** The id of the operation (an undo takes it as its target). */
  id?: string;
};
export type Fix = { lon: number; lat: number; accuracy_m?: number | null };

type Pending =
  | { entry: "operation"; operation: { id: string } & Record<string, unknown> }
  | { entry: "position"; fix: Fix; recorded_ms: number };

type Attempt = "sent" | "retry";
const RETRY_MS = 2000;

function newOperationId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export class SyncCenter {
  private queueJson: string;
  private hasPending: boolean;
  private reachable = true;
  private flushing: Promise<void> | undefined;
  private outcomes = new Map<string, SendResult>();
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private statusListeners = new Set<(status: SyncStatus) => void>();
  private queueListeners = new Set<() => void>();
  private refusalListeners = new Set<(refusal: PositionRefusal) => void>();
  private lastStatus: SyncStatus;

  constructor(
    private token: string,
    public session: () => string,
  ) {
    this.queueJson = localStorage.getItem(this.storageKey()) ?? "";
    this.hasPending = this.queueJson !== "";
    this.lastStatus = this.status;
    window.addEventListener("online", () => {
      this.reachable = true;
      this.changed();
      void this.flush();
    });
    window.addEventListener("offline", () => this.changed());
    if (this.hasPending) void this.flush();
  }

  private storageKey() {
    // The session belongs to one participant: a queue is never sent as someone else.
    return `pasago-queue-${this.token}-${this.session()}`;
  }

  private headers() {
    return { "X-Session": this.session(), "Content-Type": "application/json" };
  }

  get status(): SyncStatus {
    if (!navigator.onLine || !this.reachable) return "offline";
    return this.hasPending || this.flushing ? "syncing" : "online";
  }

  /** The stored queue (JSON for the domain code). */
  get queue(): string {
    return this.queueJson;
  }

  onStatus(listener: (status: SyncStatus) => void): () => void {
    this.statusListeners.add(listener);
    return () => this.statusListeners.delete(listener);
  }

  /** Called when entries were added or removed. */
  onQueueChange(listener: () => void): () => void {
    this.queueListeners.add(listener);
    return () => this.queueListeners.delete(listener);
  }

  /** Called when the server refuses a position for good (no vehicle yet, collection closed). */
  onPositionRefused(listener: (refusal: PositionRefusal) => void): () => void {
    this.refusalListeners.add(listener);
    return () => this.refusalListeners.delete(listener);
  }

  /** Other requests report whether the server answered, so the status follows real reachability. */
  reportNetwork(ok: boolean) {
    if (this.reachable === ok) return;
    this.reachable = ok;
    this.changed();
    if (ok) void this.flush();
  }

  private changed() {
    if (this.status !== this.lastStatus) {
      this.lastStatus = this.status;
      for (const listener of this.statusListeners) listener(this.lastStatus);
    }
  }

  private store(queueJson: string, hasPending: boolean) {
    this.queueJson = queueJson;
    this.hasPending = hasPending;
    if (hasPending) localStorage.setItem(this.storageKey(), queueJson);
    else localStorage.removeItem(this.storageKey());
    for (const listener of this.queueListeners) listener();
    this.changed();
  }

  /**
   * Sends an operation: stored first (so it survives a reload or a crash), then sent. The
   * result is the server's answer; without connection it is `{ok: true, queued: true}` and
   * the operation goes out on reconnection.
   */
  async sendOperation(kind: OperationKind): Promise<QueuedSendResult> {
    const id = newOperationId();
    const domain = await loadDomain();
    this.store(domain.queue.pushOperation(this.queueJson, JSON.stringify({ id, ...kind })), true);
    await this.flush();
    const outcome = this.outcomes.get(id);
    if (outcome) {
      this.outcomes.delete(id);
      return { ...outcome, id };
    }
    return { ok: true, queued: true, id };
  }

  /** Sends a position of this device's vehicle; stored with its time when that is not possible. */
  async sendPosition(fix: Fix): Promise<void> {
    const recordedMs = Date.now();
    if (!this.hasPending && this.reachable) {
      try {
        const attempt = await this.post({ entry: "position", fix, recorded_ms: recordedMs });
        if (attempt === "sent") {
          this.reportNetwork(true);
          return;
        }
      } catch {
        // Not sent: it goes into the queue below.
      }
      this.reachable = false;
    }
    const domain = await loadDomain();
    this.store(domain.queue.pushPosition(this.queueJson, JSON.stringify(fix), recordedMs), true);
    this.scheduleRetry();
  }

  /** Sends the queue from the front; stops at the first entry that cannot be sent. */
  flush(): Promise<void> {
    if (!this.flushing) {
      this.flushing = this.run().finally(() => {
        this.flushing = undefined;
        this.changed();
      });
      this.changed();
    }
    // Something added while the loop was ending still goes out.
    return this.flushing.then(() => (this.hasPending && this.reachable && !this.flushing ? this.flush() : undefined));
  }

  private async run() {
    const domain = await loadDomain();
    while (this.hasPending) {
      const front: Pending | null = JSON.parse(domain.queue.front(this.queueJson));
      let attempt: Attempt = "retry";
      if (front) {
        try {
          attempt = await this.post(front);
        } catch {
          attempt = "retry";
        }
      } else {
        attempt = "sent";
      }
      if (attempt === "retry") {
        this.reachable = false;
        this.changed();
        this.scheduleRetry();
        return;
      }
      this.reachable = true;
      const rest = front ? domain.queue.popFront(this.queueJson) : this.queueJson;
      const empty = domain.queue.front(rest) === "null";
      this.store(empty ? "" : rest, !empty);
    }
  }

  private scheduleRetry() {
    if (this.retryTimer) return;
    this.retryTimer = setTimeout(() => {
      this.retryTimer = undefined;
      if (this.hasPending) void this.flush();
    }, RETRY_MS);
  }

  /** One request. "sent" also covers answers the server gives for good (refused), which end the entry. */
  private async post(entry: Pending): Promise<Attempt> {
    const base = `/api/collections/${this.token}`;
    if (entry.entry === "operation") {
      const res = await fetch(`${base}/operations`, {
        method: "POST",
        headers: this.headers(),
        body: JSON.stringify(entry.operation),
      });
      if (res.status >= 500) return "retry";
      if (res.ok) this.outcomes.set(entry.operation.id, { ok: true });
      else if (res.status === 422) this.outcomes.set(entry.operation.id, { ok: false, rejected: (await res.json()).rejected });
      else this.outcomes.set(entry.operation.id, { ok: false });
      return "sent";
    }
    const ageSecs = Math.max(0, Math.round((Date.now() - entry.recorded_ms) / 1000));
    const res = await fetch(`${base}/positions`, {
      method: "POST",
      headers: this.headers(),
      body: JSON.stringify({ ...entry.fix, age_secs: ageSecs }),
    });
    if (res.status >= 500) return "retry";
    if (res.status === 409 || res.status === 403) {
      const refusal: PositionRefusal = res.status === 409 ? "no_vehicle" : "closed";
      for (const listener of this.refusalListeners) listener(refusal);
    }
    return "sent";
  }
}

const centers = new Map<string, SyncCenter>();

/** The one sync center of a collection page (all parts of the page share its queue and status). */
export function getSync(token: string, session: () => string): SyncCenter {
  let center = centers.get(token);
  if (!center) {
    center = new SyncCenter(token, session);
    centers.set(token, center);
  }
  center.session = session;
  return center;
}
