/**
 * Spec 127 (T067): the server closes its sockets with 1012 "server
 * restarting" when it shuts down, and with 1013 "try again later" when one
 * socket's work panicked. The web client must reconnect after both: its
 * catch-up query runs on every reconnect (`noteSocketConnected`), so a
 * reconnect is all it takes for the page to see what it missed.
 *
 * This drives the real `graphql-ws` client over a fake WebSocket, with the
 * same retry settings `subscriptionClient.ts` uses (`retryAttempts:
 * Infinity`). It also pins why the server does not use 1011 for a panic:
 * `graphql-ws` treats 1011 as fatal and stops retrying.
 */
import { describe, expect, it } from "vitest";
import { createClient } from "graphql-ws";

type Listener = (event: unknown) => void;

/** A WebSocket that acks the handshake, then (the first time) closes with
 * `code`. Every instance is recorded. */
function fakeSocketClass(code: number) {
  const opened: FakeSocket[] = [];
  class FakeSocket {
    static CONNECTING = 0;
    static OPEN = 1;
    static CLOSING = 2;
    static CLOSED = 3;
    readyState = 0;
    protocol = "graphql-transport-ws";
    onopen: Listener | null = null;
    onclose: Listener | null = null;
    onerror: Listener | null = null;
    onmessage: Listener | null = null;
    private listeners = new Map<string, Set<Listener>>();

    constructor() {
      opened.push(this);
      setTimeout(() => {
        this.readyState = 1;
        this.emit("open", {});
      }, 0);
    }

    addEventListener(type: string, listener: Listener) {
      if (!this.listeners.has(type)) this.listeners.set(type, new Set());
      this.listeners.get(type)?.add(listener);
    }

    removeEventListener(type: string, listener: Listener) {
      this.listeners.get(type)?.delete(listener);
    }

    private emit(type: string, event: unknown) {
      for (const listener of this.listeners.get(type) ?? []) listener(event);
      const handler = (this as unknown as Record<string, Listener | null>)[
        `on${type}`
      ];
      handler?.(event);
    }

    send(data: string) {
      const message = JSON.parse(data) as { type: string };
      if (message.type === "connection_init") {
        setTimeout(() => {
          this.emit("message", {
            data: JSON.stringify({ type: "connection_ack" }),
          });
          if (opened.indexOf(this) === 0) this.close(code, "closing");
        }, 0);
      }
    }

    close(closeCode = 1000, reason = "") {
      if (this.readyState === 3) return;
      this.readyState = 3;
      setTimeout(
        () => this.emit("close", { code: closeCode, reason, wasClean: true }),
        0,
      );
    }
  }
  return { FakeSocket, opened };
}

async function reconnectsAfter(code: number): Promise<boolean> {
  const { FakeSocket, opened } = fakeSocketClass(code);
  let failed = false;
  const client = createClient({
    url: "ws://localhost/api/ws",
    webSocketImpl: FakeSocket,
    retryAttempts: Infinity,
    retryWait: async () => undefined,
  });
  const dispose = client.subscribe(
    { query: "subscription { ticks }" },
    {
      next: () => undefined,
      error: () => (failed = true),
      complete: () => undefined,
    },
  );
  for (let i = 0; i < 50 && opened.length < 2 && !failed; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  dispose();
  await client.dispose();
  return opened.length >= 2 && !failed;
}

describe("the web client after a server-initiated close", () => {
  it("reconnects after 1012 (the server restarting)", async () => {
    expect(await reconnectsAfter(1012)).toBe(true);
  });

  it("reconnects after 1013 (one socket's work panicked)", async () => {
    expect(await reconnectsAfter(1013)).toBe(true);
  });

  it("would give up after 1011, which is why the server never sends it", async () => {
    expect(await reconnectsAfter(1011)).toBe(false);
  });
});
