/**
 * Spec 107 (research R15): a small MCP client for e2e, speaking JSON-RPC
 * over streamable HTTP with plain `fetch`, so the suite needs no MCP SDK.
 *
 * It does what an assistant's client does against `/mcp`: `initialize`,
 * keep the `mcp-session-id` the server hands back, send
 * `notifications/initialized`, then list and call tools with a bearer
 * token. The PKCE helpers serve the OAuth flow (contracts/oauth.md).
 */
import { createHash, randomBytes } from "node:crypto";

export interface McpTool {
  name: string;
  description?: string;
  inputSchema: Record<string, unknown>;
  annotations?: { readOnlyHint?: boolean; destructiveHint?: boolean };
}

export interface McpCallResult {
  isError?: boolean;
  content: { type: string; text?: string }[];
}

export class McpHttpError extends Error {
  readonly status: number;
  readonly body: string;
  readonly wwwAuthenticate: string | null;

  constructor(status: number, body: string, wwwAuthenticate: string | null) {
    super(`MCP HTTP ${status}: ${body.slice(0, 200)}`);
    this.status = status;
    this.body = body;
    this.wwwAuthenticate = wwwAuthenticate;
  }
}

interface JsonRpcResponse<T> {
  jsonrpc: "2.0";
  id: number;
  result?: T;
  error?: { code: number; message: string };
}

export interface McpClientOptions {
  /** The instance's origin, e.g. `http://localhost:8080`. */
  origin: string;
  token: string;
  /** The endpoint's path; `/mcp` unless the contract changes. */
  path?: string;
  clientName?: string;
}

export class McpClient {
  private nextId = 1;
  private sessionId: string | null = null;
  instructions: string | undefined;
  serverInfo: { name: string; version: string } | undefined;

  private readonly options: McpClientOptions;

  constructor(options: McpClientOptions) {
    this.options = options;
  }

  private get url(): string {
    return `${this.options.origin}${this.options.path ?? "/mcp"}`;
  }

  private headers(): Record<string, string> {
    const headers: Record<string, string> = {
      authorization: `Bearer ${this.options.token}`,
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      "mcp-protocol-version": "2025-06-18",
    };
    if (this.sessionId) headers["mcp-session-id"] = this.sessionId;
    return headers;
  }

  private async post(body: unknown): Promise<Response> {
    const response = await fetch(this.url, {
      method: "POST",
      headers: this.headers(),
      body: JSON.stringify(body),
    });
    if (!response.ok && response.status !== 202) {
      throw new McpHttpError(
        response.status,
        await response.text(),
        response.headers.get("www-authenticate"),
      );
    }
    return response;
  }

  /** One request, answered as JSON or as a single SSE message. */
  private async request<T>(method: string, params?: unknown): Promise<T> {
    const id = this.nextId++;
    const response = await this.post({ jsonrpc: "2.0", id, method, params });
    const session = response.headers.get("mcp-session-id");
    if (session) this.sessionId = session;
    const message = await readMessage<T>(response, id);
    if (message.error) {
      throw new Error(`MCP ${method}: ${message.error.message}`);
    }
    return message.result as T;
  }

  async initialize(): Promise<void> {
    const result = await this.request<{
      instructions?: string;
      serverInfo: { name: string; version: string };
    }>("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: {
        name: this.options.clientName ?? "thunderforge-e2e",
        version: "0",
      },
    });
    this.instructions = result.instructions;
    this.serverInfo = result.serverInfo;
    await this.post({ jsonrpc: "2.0", method: "notifications/initialized" });
  }

  async listTools(): Promise<McpTool[]> {
    const tools: McpTool[] = [];
    let cursor: string | undefined;
    do {
      const page = await this.request<{
        tools: McpTool[];
        nextCursor?: string;
      }>("tools/list", cursor ? { cursor } : {});
      tools.push(...page.tools);
      cursor = page.nextCursor;
    } while (cursor);
    return tools;
  }

  callTool(
    name: string,
    args: Record<string, unknown> = {},
  ): Promise<McpCallResult> {
    return this.request<McpCallResult>("tools/call", {
      name,
      arguments: args,
    });
  }

  /** The text of a successful call, parsed as JSON. */
  async callJson<T = unknown>(
    name: string,
    args: Record<string, unknown> = {},
  ): Promise<T> {
    const result = await this.callTool(name, args);
    const text = result.content.find((c) => c.type === "text")?.text ?? "";
    if (result.isError) throw new Error(`${name}: ${text}`);
    return JSON.parse(text) as T;
  }

  async close(): Promise<void> {
    if (!this.sessionId) return;
    await fetch(this.url, { method: "DELETE", headers: this.headers() });
    this.sessionId = null;
  }
}

async function readMessage<T>(
  response: Response,
  id: number,
): Promise<JsonRpcResponse<T>> {
  const type = response.headers.get("content-type") ?? "";
  const text = await response.text();
  if (!type.includes("text/event-stream")) {
    return JSON.parse(text) as JsonRpcResponse<T>;
  }
  // Server-sent events: the answer is the `data:` of the event whose
  // JSON-RPC id is ours (a server may send notifications first).
  for (const event of text.split(/\r?\n\r?\n/)) {
    const data = event
      .split(/\r?\n/)
      .filter((line) => line.startsWith("data:"))
      .map((line) => line.slice(5).trimStart())
      .join("\n");
    if (!data) continue;
    const message = JSON.parse(data) as JsonRpcResponse<T>;
    if (message.id === id) return message;
  }
  throw new Error(`MCP: no answer to request ${id} in the event stream`);
}

/** RFC 7636 §4.1: 43–128 characters of the unreserved set. */
export function codeVerifier(): string {
  return base64Url(randomBytes(32));
}

/** RFC 7636 §4.2: BASE64URL(SHA256(ASCII(code_verifier))). */
export function codeChallengeS256(verifier: string): string {
  return base64Url(createHash("sha256").update(verifier, "ascii").digest());
}

function base64Url(bytes: Buffer): string {
  return bytes
    .toString("base64")
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}
