import {
  initSync,
  start,
  advance,
  type Transition,
} from "../wasm/roder_durable";
import module from "../wasm/roder_durable_bg.wasm";

initSync({ module });

type Run = {
  revision: number;
  attempts: number;
  checkpoint: ArrayBuffer;
  tool: string | null;
  outcome: string | null;
  size: number;
};

// Keep even the worst case (tool arguments in checkpoint AND next tool)
// below SQLite's 2 MiB row limit. Bound replay memory separately.
const maxBytes = 512 * 1024;
const bytes = (text: string) => new TextEncoder().encode(text).length;

export class RunStore {
  private sql: SqlStorage;

  constructor(private storage: DurableObjectStorage) {
    this.sql = storage.sql;
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS run (
        id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL DEFAULT 0,
        attempts INTEGER NOT NULL DEFAULT 0, checkpoint BLOB NOT NULL,
        tool TEXT, outcome TEXT, size INTEGER NOT NULL
      );
      CREATE TABLE IF NOT EXISTS history (
        revision INTEGER PRIMARY KEY, payload TEXT NOT NULL, usage TEXT
      );
    `);
  }

  current() {
    return this.sql.exec<Run>("SELECT * FROM run").toArray()[0] ?? null;
  }

  usage() {
    const rows = this.sql.exec<{ usage: string }>(
      "SELECT usage FROM history WHERE usage IS NOT NULL ORDER BY revision",
    );
    return rows.toArray().map((row) => JSON.parse(row.usage));
  }

  create(input: string) {
    if (bytes(input) > maxBytes) throw new Error("Run input too large");
    const initial = start(input);
    try {
      const request = initial.request!;
      this.storage.transactionSync(() => {
        this.sql.exec(
          "INSERT INTO run(id, checkpoint, size) VALUES(1, ?, ?)",
          initial.checkpoint,
          bytes(request),
        );
        this.sql.exec("INSERT INTO history VALUES(0, ?, NULL)", request);
      });
    } finally {
      initial.free();
    }
  }

  effect(run: Run) {
    if (run.tool) return { Tool: JSON.parse(run.tool) };
    const rows = this.sql.exec<{ payload: string }>(
      "SELECT payload FROM history ORDER BY revision",
    );
    const request = JSON.parse(rows.next().value!.payload);
    for (const row of rows) {
      for (const item of JSON.parse(row.payload)) request.transcript.push(item);
    }
    return { Infer: request };
  }

  reserve() {
    this.sql.exec("UPDATE run SET attempts=attempts+1");
  }

  complete(run: Run, event: string) {
    const raw = new Uint8Array(run.checkpoint);
    let next: Transition;
    try {
      if (bytes(event) > maxBytes) throw new Error("Oversize");
      next = advance(raw, event);
    } catch {
      next = advance(
        raw,
        JSON.stringify({ failed: "Invalid or oversized effect result" }),
      );
    }
    if (
      run.size + bytes(next.items) > 4 * 1024 * 1024 ||
      bytes(next.items) > 1024 * 1024 ||
      next.checkpoint.length > maxBytes
    ) {
      next.free();
      next = advance(
        raw,
        JSON.stringify({ failed: "Run storage limit exceeded" }),
      );
    }
    try {
      const items = next.items;
      return this.storage.transactionSync(() => {
        const updated = this.sql.exec(
          `UPDATE run SET revision=revision+1, attempts=0, checkpoint=?, tool=?, outcome=?,
           size=size+? WHERE revision=? AND outcome IS NULL`,
          next.checkpoint,
          next.tool ?? null,
          next.outcome ?? null,
          bytes(items),
          run.revision,
        );
        if (!updated.rowsWritten) throw new Error("Stale revision");
        this.sql.exec(
          "INSERT INTO history VALUES(?, ?, ?)",
          run.revision + 1,
          items,
          next.usage ?? null,
        );
        return Boolean(next.outcome);
      });
    } finally {
      next.free();
    }
  }
}
