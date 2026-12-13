import { retry, type Backoff } from "@thunderforge/retry";
import { withCsrf } from "@/api/http";
import { withLastEvent } from "@/api/lastEvent";
import { withViewAs } from "@/api/viewAs";
import { traceRequest } from "@/api/requestTracing";
import { reportPlayPausedIn } from "@/api/playPauseSignal";
import { reportSessionRefused } from "@/api/sessionExpiry";

/**
 * The single GraphQL transport for `apps/web`.
 *
 * Before this, `postGraphQL` was privately re-declared in 23 files under
 * `src/api/`. Auditing them found the divergence was almost entirely
 * formatting — only two real differences existed (a custom endpoint in
 * `moderation.ts`, and the multipart uploader in `assets.ts`/`lore.ts`), both
 * folded in here. Consolidating was therefore safe; the value is in what every
 * copy got *wrong* together, fixed once below.
 *
 * Failure modes the duplicated version handled badly:
 *
 * 1. **Non-JSON responses.** Every copy did `await response.json()`
 *    unconditionally. A 502 from a proxy, an HTML error page, or an empty body
 *    threw `SyntaxError: Unexpected token '<'` — which tells a user nothing and
 *    a developer almost nothing. This is the most common real-world failure.
 * 2. **Network failures.** A rejected `fetch` surfaced as the browser's raw
 *    `TypeError: Failed to fetch`.
 * 3. **Multiple GraphQL errors.** Only `errors[0]` was ever shown; the rest
 *    were silently dropped.
 * 4. **No operation context.** Nothing said *which* query failed, so a logged
 *    "GraphQL request failed" was untraceable.
 * 5. **No timeout.** A hung request hung the calling view forever.
 *
 * Partial responses (`data` AND `errors` both present) still throw rather than
 * returning partial data. That is deliberate: callers here are typed as
 * receiving complete results, and silently handing back half a payload would
 * push the failure somewhere harder to diagnose.
 */

export const GRAPHQL_ENDPOINT = "/api/graphql";

/** Generous by design — every GraphQL call in this app is small, so this is a
 * guard against a hung connection rather than a latency budget. Callers doing
 * something genuinely slow can raise or disable it. */
export const DEFAULT_TIMEOUT_MS = 30_000;

type GraphQLErrorEntry = {
  message?: string;
  /**
   * The server's machine-readable classification, when it set one.
   *
   * Kept because some refusals are not failures. A contested pickup returns
   * `ALREADY_TAKEN` (spec 031 FR-016) and means "somebody was quicker" — a
   * caller has to be able to tell that from a genuine error, and matching on
   * the human-readable message would break the first time it is reworded.
   */
  extensions?: Record<string, unknown>;
};

type GraphQLResponse<TData> = {
  data?: TData;
  errors?: GraphQLErrorEntry[];
};

export interface GraphQLRequestOptions {
  /** Override the endpoint (used by the moderation admin surface). */
  endpoint?: string;
  /** Milliseconds before aborting. `null` disables the timeout entirely. */
  timeoutMs?: number | null;
  /**
   * Whether a refusal because the world is paused sends the page to the
   * notice (spec 051). On by default. Off for a caller that holds unsaved
   * work and says so itself — the hero builder keeps a hero that could not
   * be saved, so it can be saved after the world resumes or exported (spec
   * 044 Edge Cases). The subscription client's `announcePause` is the same
   * switch for a stream.
   */
  announcePause?: boolean;
  /**
   * Upload progress for a multipart request, in bytes. `fetch` cannot report
   * it, so a call that asks for progress is sent with `XMLHttpRequest`.
   */
  onUploadProgress?: (sent: number, total: number) => void;
}

/**
 * An error from a GraphQL call, carrying enough context to be diagnosable
 * from a log line alone.
 */
export class GraphQLRequestError extends Error {
  readonly operation: string | undefined;
  readonly status: number | undefined;
  /** Every message the server returned, not just the first. */
  readonly errors: string[];
  /**
   * Every `extensions.code` the server returned.
   *
   * Empty for a transport failure or an unreadable body, which is honest: no
   * code was returned, rather than one that could not be read.
   */
  readonly codes: string[];
  /**
   * Every error's `extensions`, in the order the server returned them, for a
   * refusal that says more than its code. `PAUSE_ALREADY_LIFTED` carries who
   * lifted the pause and when (spec 051 FR-040), and the operator who lost
   * the race is told exactly that.
   */
  readonly extensions: Record<string, unknown>[];
  /**
   * True when the request never reached the server — offline, DNS, a reset
   * connection, or a timeout — as opposed to a server that answered and
   * refused.
   *
   * Callers need the distinction and were left to infer it from the *absence*
   * of a status and of error messages, which is a fragile way to ask a
   * question this class already knows the answer to. Spec 036 FR-039 turns on
   * it: a companion surface that has lost the server must say so and send the
   * person to the play field, and that is a different sentence from "the
   * server considered your request and said no".
   */
  readonly transport: boolean;

  constructor(
    message: string,
    details: {
      operation?: string;
      status?: number;
      errors?: string[];
      codes?: string[];
      extensions?: Record<string, unknown>[];
      transport?: boolean;
    } = {},
  ) {
    super(message);
    this.name = "GraphQLRequestError";
    this.operation = details.operation;
    this.status = details.status;
    this.errors = details.errors ?? [];
    this.codes = details.codes ?? [];
    this.extensions = details.extensions ?? [];
    this.transport = details.transport ?? false;
  }

  /** Whether the server classified this refusal as `code`. */
  hasCode(code: string): boolean {
    return this.codes.includes(code);
  }

  /** The extensions of the first error the server classified as `code`. */
  extensionsFor(code: string): Record<string, unknown> | undefined {
    return this.extensions.find((entry) => entry.code === code);
  }
}

/**
 * Best-effort operation name for error context, e.g. `WorldAbilities` from
 * `query WorldAbilities($worldId: UUID!) { ... }`. Purely diagnostic — a query
 * without a name is fine and simply yields `undefined`.
 */
export function operationNameOf(query: string): string | undefined {
  return /\b(?:query|mutation|subscription)\s+([A-Za-z_][A-Za-z0-9_]*)/.exec(
    query,
  )?.[1];
}

/**
 * Whether a document only reads. A query that never reached the server is
 * sent again; a mutation never is, since one that seemed to fail may have
 * landed.
 */
export function isQuery(query: string): boolean {
  return /^\s*(?:query\b|\{)/.test(query);
}

/** How a read that could not reach the server tries again. */
const QUERY_RETRIES = 2;
const TRANSPORT_BACKOFF: Backoff = { baseMs: 250, maxMs: 2000, jitter: "full" };

function collectMessages(errors: GraphQLErrorEntry[] | undefined): string[] {
  return (errors ?? [])
    .map((e) => e?.message)
    .filter((m): m is string => typeof m === "string" && m.trim() !== "");
}

/** Every `extensions.code` the server set, in the order it returned them. */
function collectCodes(errors: GraphQLErrorEntry[] | undefined): string[] {
  return (errors ?? [])
    .map((e) => e?.extensions?.code)
    .filter((c): c is string => typeof c === "string" && c.trim() !== "");
}

/**
 * Reads a response body as a GraphQL payload without assuming it is JSON.
 *
 * Returns `null` when the body is not parseable, so the caller can report the
 * HTTP status instead of a `SyntaxError` about an unexpected `<`.
 */
async function readPayload<TData>(
  response: Response,
): Promise<GraphQLResponse<TData> | null> {
  let raw: string;
  try {
    raw = await response.text();
  } catch {
    return null;
  }
  if (raw.trim() === "") {
    return null;
  }
  try {
    return JSON.parse(raw) as GraphQLResponse<TData>;
  } catch {
    return null;
  }
}

/** Every error's `extensions` object, skipping errors that carry none. */
function collectExtensions(
  errors: GraphQLErrorEntry[] | undefined,
): Record<string, unknown>[] {
  return (errors ?? [])
    .map((e) => e?.extensions)
    .filter(
      (x): x is Record<string, unknown> =>
        typeof x === "object" && x !== null && !Array.isArray(x),
    );
}

/** Shared result handling for both the JSON and multipart paths. */
function unwrap<TData>(
  payload: GraphQLResponse<TData> | null,
  response: Response,
  operation: string | undefined,
  notOkFallback: string,
  announcePause = true,
): TData {
  // Spec 036 FR-009. A 401 is the server saying this session is no longer
  // accepted, and it is said the same way whether the session was revoked from
  // another device, expired, or belongs to an account that has since been
  // disabled. Announced here, once, for every request in the app — see
  // `sessionExpiry` for why this is the transport's job and not the router's.
  //
  // Note this runs *before* the throws below: the caller's own error handling
  // still happens, and still says whatever it says beside the thing that
  // failed. This only adds the fact that the session is gone.
  if (response.status === 401) {
    reportSessionRefused();
  }

  if (payload === null) {
    // Non-JSON or empty body — report the status, which is the only real
    // information available, rather than a JSON parse error.
    throw new GraphQLRequestError(
      response.ok
        ? "The server returned an unreadable response."
        : `${notOkFallback} (HTTP ${response.status})`,
      { operation, status: response.status },
    );
  }

  // Spec 051: a refusal because an operator paused the world is announced
  // once, here, for every request in the app, exactly as a 401 is above. The
  // caller still throws and still says whatever it says; the page that owns
  // play is what leaves for the notice (`api/playPauseSignal`).
  if (announcePause) reportPlayPausedIn(payload.errors);

  const messages = collectMessages(payload.errors);
  const codes = collectCodes(payload.errors);

  if (!response.ok || messages.length > 0) {
    throw new GraphQLRequestError(
      messages.length > 0
        ? messages.join("; ")
        : `${notOkFallback} (HTTP ${response.status})`,
      {
        operation,
        status: response.status,
        errors: messages,
        codes,
        extensions: collectExtensions(payload.errors),
      },
    );
  }

  if (payload.data === undefined || payload.data === null) {
    throw new GraphQLRequestError("GraphQL response did not include data", {
      operation,
      status: response.status,
    });
  }

  return payload.data;
}

async function send(
  url: string,
  init: RequestInit,
  operation: string | undefined,
  timeoutMs: number | null,
  retries = 0,
): Promise<Response> {
  const controller = timeoutMs === null ? null : new AbortController();
  const timer =
    controller === null
      ? null
      : setTimeout(() => controller.abort(), timeoutMs ?? 0);

  try {
    // A dropped connection is retried within the timeout, never a timeout.
    return await retry(
      () => fetch(url, { ...init, signal: controller?.signal }),
      {
        ...TRANSPORT_BACKOFF,
        retries,
        shouldRetry: () => !controller?.signal.aborted,
      },
    );
  } catch {
    if (controller?.signal.aborted) {
      throw new GraphQLRequestError(
        "The request timed out. Please try again.",
        { operation, transport: true },
      );
    }
    // A rejected fetch is a transport failure — DNS, offline, CORS, connection
    // reset. The browser's raw TypeError is not useful to a user.
    throw new GraphQLRequestError(
      "Could not reach the server. Check your connection.",
      { operation, transport: true },
    );
  } finally {
    if (timer !== null) {
      clearTimeout(timer);
    }
  }
}

/**
 * `send` for a request whose upload progress is wanted. The response is
 * rebuilt as a `Response`, so the rest of the client reads it unchanged.
 * Like an upload through `send`, it has no timeout.
 */
function sendWithProgress(
  url: string,
  init: { headers: HeadersInit; body: FormData },
  operation: string | undefined,
  onProgress: (sent: number, total: number) => void,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", url);
    for (const [name, value] of new Headers(init.headers)) {
      xhr.setRequestHeader(name, value);
    }
    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable) onProgress(event.loaded, event.total);
    };
    xhr.onload = () =>
      resolve(
        new Response(xhr.responseText, {
          status: xhr.status,
          statusText: xhr.statusText,
        }),
      );
    xhr.onerror = () =>
      reject(
        new GraphQLRequestError(
          "Could not reach the server. Check your connection.",
          { operation, transport: true },
        ),
      );
    xhr.send(init.body);
  });
}

/** POST a GraphQL query or mutation. */
export async function postGraphQL<TData>(
  query: string,
  variables?: Record<string, unknown>,
  options: GraphQLRequestOptions = {},
): Promise<TData> {
  const operation = operationNameOf(query);
  // Spec 086 US7: a sampled session's request names its browser span, and
  // the server's span joins it. Off or unsampled, there is no header.
  const trace = traceRequest(query);
  let ok = false;
  try {
    const response = await send(
      options.endpoint ?? GRAPHQL_ENDPOINT,
      {
        method: "POST",
        credentials: "same-origin",
        headers: withViewAs(
          withLastEvent(
            withCsrf({
              "Content-Type": "application/json",
              ...(trace ? { traceparent: trace.traceparent } : {}),
            }),
          ),
        ),
        body: JSON.stringify({ query, variables }),
      },
      operation,
      options.timeoutMs === undefined ? DEFAULT_TIMEOUT_MS : options.timeoutMs,
      isQuery(query) ? QUERY_RETRIES : 0,
    );

    const data = unwrap<TData>(
      await readPayload<TData>(response),
      response,
      operation,
      "Request failed",
      options.announcePause ?? true,
    );
    ok = true;
    return data;
  } finally {
    try {
      trace?.end(ok);
    } catch {
      // Telemetry never fails a request.
    }
  }
}

/**
 * `postGraphQL` for an operation whose server may answer with complete data
 * and a non-fatal error beside it.
 *
 * Partial responses still throw everywhere else (see the top of this file).
 * This is the exception, and it is narrow: only when data came back and every
 * error carries one of `tolerated` as its code. Those codes come back to the
 * caller, which says what they mean. Any other error throws as `postGraphQL`
 * would. `createWorld`'s `STARTING_MAP_FAILED` (spec 088 FR-025) is the case:
 * the world was made, and only its map was not.
 */
export async function postGraphQLTolerating<TData>(
  query: string,
  variables: Record<string, unknown> | undefined,
  tolerated: readonly string[],
  options: GraphQLRequestOptions = {},
): Promise<{ data: TData; notices: string[] }> {
  const operation = operationNameOf(query);
  const response = await send(
    options.endpoint ?? GRAPHQL_ENDPOINT,
    {
      method: "POST",
      credentials: "same-origin",
      headers: withViewAs(
        withLastEvent(withCsrf({ "Content-Type": "application/json" })),
      ),
      body: JSON.stringify({ query, variables }),
    },
    operation,
    options.timeoutMs === undefined ? DEFAULT_TIMEOUT_MS : options.timeoutMs,
  );
  const payload = await readPayload<TData>(response);
  const errors = payload?.errors ?? [];
  const codes = collectCodes(errors);
  if (
    response.ok &&
    payload?.data != null &&
    errors.length > 0 &&
    codes.length === errors.length &&
    codes.every((code) => tolerated.includes(code))
  ) {
    return { data: payload.data, notices: codes };
  }
  const data = unwrap<TData>(
    payload,
    response,
    operation,
    "Request failed",
    options.announcePause ?? true,
  );
  return { data, notices: [] };
}

/**
 * POST a GraphQL mutation carrying one file, per the GraphQL multipart request
 * spec. Used by the lore and canvas image uploads.
 *
 * Uploads get **no timeout by default** — a large file over a slow link is
 * legitimately slow, and aborting it mid-transfer would be worse than waiting.
 */
export async function postGraphQLMultipart<TData>(
  query: string,
  variables: Record<string, unknown>,
  file: Blob,
  filePathInVariables: string,
  options: GraphQLRequestOptions = {},
): Promise<TData> {
  const operation = operationNameOf(query);

  const formData = new FormData();
  formData.append(
    "operations",
    JSON.stringify({
      query,
      variables: { ...variables, [filePathInVariables]: null },
    }),
  );
  formData.append(
    "map",
    JSON.stringify({ "0": [`variables.${filePathInVariables}`] }),
  );
  formData.append("0", file);

  const url = options.endpoint ?? GRAPHQL_ENDPOINT;
  const response = options.onUploadProgress
    ? await sendWithProgress(
        url,
        { headers: withViewAs(withLastEvent(withCsrf())), body: formData },
        operation,
        options.onUploadProgress,
      )
    : await send(
        url,
        {
          method: "POST",
          credentials: "same-origin",
          // Deliberately no Content-Type: the browser sets the multipart
          // boundary itself when the body is a FormData instance.
          headers: withViewAs(withLastEvent(withCsrf())),
          body: formData,
        },
        operation,
        options.timeoutMs === undefined ? null : options.timeoutMs,
      );

  return unwrap<TData>(
    await readPayload<TData>(response),
    response,
    operation,
    "Upload failed",
    options.announcePause ?? true,
  );
}
