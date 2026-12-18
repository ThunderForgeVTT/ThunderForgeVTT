/**
 * Spec 115 US5 (FR-021): what a value will do, in a sentence, beside the
 * field. Pure and keyed by setting, so a guided setup's review and the
 * settings row say the same thing. A value this cannot read says nothing
 * rather than guessing.
 */

function count(raw: string | null | undefined): number | null {
  if (raw == null || raw.trim() === "") return null;
  const n = Number(raw);
  return Number.isInteger(n) && n >= 0 ? n : null;
}

function pictures(n: number): string {
  return n === 1 ? "1 picture" : `${n} pictures`;
}

/** The other values a sentence depends on, by key. */
export type Siblings = Readonly<Record<string, string | null | undefined>>;

const EFFECTS: Record<
  string,
  (value: string | null | undefined, siblings: Siblings) => string | null
> = {
  "imagegen.daily_per_user": (value) => {
    const n = count(value);
    if (n === null) return null;
    return n === 0
      ? "Nobody can make pictures: the daily allowance per person is 0."
      : `Each person can make ${pictures(n)} a day.`;
  },
  "imagegen.daily_per_instance": (value) => {
    const n = count(value);
    if (n === null) return null;
    return n === 0
      ? "Nobody can make pictures: this instance's daily allowance is 0."
      : `This instance makes at most ${pictures(n)} a day, for everyone together.`;
  },
  "imagegen.max_in_flight_per_user": (value) => {
    const n = count(value);
    if (n === null) return null;
    return `Each person can wait on ${pictures(n)} at once.`;
  },
  "imagegen.timeout_seconds": (value) => {
    const n = count(value);
    if (n === null) return null;
    return `A picture not finished after ${n} seconds is given up, and does not count against anyone's allowance.`;
  },
  "mail.port": (value, siblings) => {
    const port = count(value);
    if (port === null) return null;
    const security = siblings["mail.security"];
    if (port === 465 && security !== "implicit") {
      return "Port 465 usually expects implicit TLS; with this security setting the server may not answer.";
    }
    if (port === 587 && security === "implicit") {
      return "Port 587 usually expects STARTTLS; with implicit TLS the server may not answer.";
    }
    return `Mail is sent to port ${port}.`;
  },
  "mail.security": (value) => {
    switch (value) {
      case "none":
        return "Mail and the password travel unencrypted. Only for a server on the same machine or network.";
      case "starttls":
        return "The connection starts plain and is upgraded to TLS before the password is sent.";
      case "implicit":
        return "The connection is encrypted from the first byte.";
      default:
        return null;
    }
  },
};

/** The sentence for `key` at `value`, or null when there is none. */
export function settingEffect(
  key: string,
  value: string | null | undefined,
  siblings: Siblings = {},
): string | null {
  return EFFECTS[key]?.(value, siblings) ?? null;
}
