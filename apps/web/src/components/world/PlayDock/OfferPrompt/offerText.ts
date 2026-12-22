import type { OfferPartRecord, OfferRecord } from "@/types/attack";

/** `paralyzed` → `Paralyzed`; the server sends the condition's id. */
export function conditionName(id: string | null | undefined): string {
  if (!id) return "a condition";
  return id
    .split(/[_-]/)
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ");
}

/**
 * The question an offer asks, by what taking it does (spec 046; spec 126
 * adds conditions, their endings and an effect's end).
 */
export function offerQuestion(offer: OfferRecord): string {
  const who = offer.target.label;
  switch (offer.offerKind) {
    case "CONDITION":
      return `${who}: become ${conditionName(offer.conditionId)}?`;
    case "CONDITION_END":
      return `${who}: no longer ${conditionName(offer.conditionId)}?`;
    case "EFFECT_END":
      return `${who}: end the effect it keeps up?`;
    case "HEALING":
      return `${who}: take ${offer.amount} healing?`;
    default: {
      const halved =
        offer.rolledAmount != null && offer.rolledAmount !== offer.amount
          ? ` (of ${offer.rolledAmount} rolled)`
          : "";
      return offer.kind === "HEALING"
        ? `${who}: take ${offer.amount} healing?`
        : `${who}: take ${offer.amount} damage${halved}?`;
    }
  }
}

/** What the Take and Decline buttons say to a screen reader. */
export function offerSubject(offer: OfferRecord): string {
  switch (offer.offerKind) {
    case "CONDITION":
      return `${conditionName(offer.conditionId)} for ${offer.target.label}`;
    case "CONDITION_END":
      return `the end of ${conditionName(offer.conditionId)} for ${offer.target.label}`;
    case "EFFECT_END":
      return `the end of the effect for ${offer.target.label}`;
    default: {
      const change = offer.kind === "HEALING" ? "healing" : "damage";
      return `${offer.amount} ${change} for ${offer.target.label}`;
    }
  }
}

/** One reason a part was adjusted, in words; `null` for none worth saying. */
export function adjustmentText(reason: string): string | null {
  const [kind, id] = reason.split(":");
  switch (kind) {
    case "immune":
      return `immune to ${id}`;
    case "resistant":
      return `resistant to ${id}`;
    case "vulnerable":
      return `vulnerable to ${id}`;
    case "resistant_all":
      return `resistant to all damage (${conditionName(id)})`;
    case "half_on_success":
      return "half on a success";
    default:
      return null;
  }
}

/**
 * Each adjusted part of an offer's damage, as a line the table reads:
 * "resistant to slashing: 7 → 3", "immune to fire: 6 → 0". A part left as
 * rolled says nothing.
 */
export function partLines(
  parts: OfferPartRecord[] | null | undefined,
): string[] {
  return (parts ?? []).flatMap((part) => {
    const said = part.reasons
      .map(adjustmentText)
      .filter((text): text is string => text !== null);
    if (said.length === 0) return [];
    return [`${said.join(", ")}: ${part.rolled} → ${part.applied}`];
  });
}
