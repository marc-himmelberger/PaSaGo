// Client side of the operation log (ADR 0003): sends operations and follows the
// server's log live by long polling (see crates/server/src/oplog.rs). The state is
// derived from the log by the domain code (WASM), never computed here.
import { loadDomain } from "./domain";

export type VehicleIconId = "duck" | "hedgehog" | "snail" | "frog" | "penguin" | "owl" | "octopus" | "pig";

/** The 8 icons in display order, with a picture and the German name. */
export const VEHICLE_ICONS: { id: VehicleIconId; emoji: string; label: string }[] = [
  { id: "duck", emoji: "🦆", label: "Ente" },
  { id: "hedgehog", emoji: "🦔", label: "Igel" },
  { id: "snail", emoji: "🐌", label: "Schnecke" },
  { id: "frog", emoji: "🐸", label: "Frosch" },
  { id: "penguin", emoji: "🐧", label: "Pinguin" },
  { id: "owl", emoji: "🦉", label: "Eule" },
  { id: "octopus", emoji: "🐙", label: "Oktopus" },
  { id: "pig", emoji: "🐷", label: "Schwein" },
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
};

/** What an operation does; the same shapes as `domain::oplog::OperationKind`. */
export type OperationKind =
  | { type: "create_vehicle"; team_name: string; icon: VehicleIconId }
  | { type: "join_vehicle"; vehicle_id: string }
  | { type: "leave_vehicle" }
  | { type: "claim_area"; area_id: number }
  | { type: "mark_collected"; pieces: PieceTarget[] }
  | { type: "undo"; target: string };

export type SendResult = { ok: true } | { ok: false; rejected?: string };

function newOperationId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export class OperationLog {
  private entries: unknown[] = [];
  private lastSeq = 0;
  private running = false;
  private abort = new AbortController();
  state: CollectionState = { vehicles: [], last_seq: 0, claims: {}, pieces: {} };

  constructor(
    private token: string,
    private session: () => string,
    private onChange: (state: CollectionState) => void,
  ) {}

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

  /** Starts following the log. */
  start() {
    if (this.running) return;
    this.running = true;
    this.abort = new AbortController();
    void this.follow();
  }

  stop() {
    this.running = false;
    this.abort.abort();
  }

  /**
   * Sends an operation. It gets an id once and is resent with the same id until
   * the server answers, which is harmless: the server applies an id only once.
   */
  async send(kind: OperationKind): Promise<SendResult> {
    const body = JSON.stringify({ id: newOperationId(), ...kind });
    for (let attempt = 0; attempt < 5; attempt++) {
      try {
        const res = await fetch(this.url(), { method: "POST", headers: this.headers(), body });
        if (res.ok) {
          await this.pull(0);
          return { ok: true };
        }
        if (res.status === 422) return { ok: false, rejected: (await res.json()).rejected };
        if (res.status < 500) return { ok: false };
      } catch {
        // Network trouble: try again with the same id.
      }
      await new Promise((r) => setTimeout(r, 500 * (attempt + 1)));
    }
    return { ok: false };
  }

  private async follow() {
    while (this.running) {
      try {
        await this.pull(20);
      } catch {
        if (!this.running) return;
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
    const domain = await loadDomain();
    this.state = JSON.parse(domain.deriveState(JSON.stringify(this.entries)));
    this.onChange(this.state);
  }
}
