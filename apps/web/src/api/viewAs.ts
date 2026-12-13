/**
 * Spec 105 (FR-016a): a Game Master seeing the world as one of its players.
 *
 * Kept per tab in `sessionStorage`, so it never outlives the tab and never
 * follows the Game Master into another. While it is set every request to
 * the server carries `X-Tf-View-As`; the server answers reads for that
 * player and refuses every change.
 */

export const VIEW_AS_HEADER = "X-Tf-View-As";
const STORAGE_KEY = "tf:view-as";
const EVENT = "tf:view-as";

export interface ViewAs {
  worldId: string;
  userId: string;
  username: string;
}

function read(): ViewAs | null {
  try {
    const raw = sessionStorage.getItem(STORAGE_KEY);
    return raw ? (JSON.parse(raw) as ViewAs) : null;
  } catch {
    return null;
  }
}

let current: ViewAs | null = typeof window === "undefined" ? null : read();

export function getViewAs(): ViewAs | null {
  return current;
}

export function setViewAs(next: ViewAs | null): void {
  current = next;
  try {
    if (next) sessionStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    else sessionStorage.removeItem(STORAGE_KEY);
  } catch {
    // Without storage it lasts for this page.
  }
  window.dispatchEvent(new CustomEvent(EVENT));
}

export function onViewAsChange(listener: () => void): () => void {
  window.addEventListener(EVENT, listener);
  return () => window.removeEventListener(EVENT, listener);
}

/** Adds the header while a view-as is set. */
export function withViewAs(headers: HeadersInit = {}): HeadersInit {
  return current ? { ...headers, [VIEW_AS_HEADER]: current.userId } : headers;
}
