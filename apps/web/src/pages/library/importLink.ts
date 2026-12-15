/**
 * Spec 107 US5 (R14): an AI assistant's link into the book import.
 *
 * An assistant cannot send a book; it hands its person a link,
 * `/library?import=<token>&world=<id>`. Opened here, signed in as that
 * person, the link is redeemed (it works for them alone, once, within 30
 * minutes), the ordinary import runs in the browser, and the book is then
 * recorded on the link so it counts in the assistant's usage. The world it
 * names is where the book is offered to be switched on afterwards.
 */
import { postGraphQL } from "@/api/graphqlClient";

export interface ImportLink {
  token: string;
  /** The world the link names; the server's answer is what is used. */
  worldId: string;
}

export interface RedeemedLink {
  worldId: string;
  worldName: string;
}

/** The link in a page's query string, or `null` when there is none. */
export function readImportLink(search: string): ImportLink | null {
  const params = new URLSearchParams(search);
  const token = params.get("import")?.trim();
  const worldId = params.get("world")?.trim();
  if (!token || !worldId) return null;
  return { token, worldId };
}

/** The query string without the link, so a reload does not try it again. */
export function withoutImportLink(search: string): string {
  const params = new URLSearchParams(search);
  params.delete("import");
  params.delete("world");
  const rest = params.toString();
  return rest ? `?${rest}` : "";
}

export async function redeemImportLink(token: string): Promise<RedeemedLink> {
  const data = await postGraphQL<{
    redeemAssistantImportLink: RedeemedLink;
  }>(
    `mutation RedeemAssistantImportLink($token: String!) {
       redeemAssistantImportLink(token: $token) { worldId worldName }
     }`,
    { token },
  );
  return data.redeemAssistantImportLink;
}

export async function attributeImport(
  token: string,
  compendiumId: string,
): Promise<boolean> {
  const data = await postGraphQL<{ attributeAssistantImport: boolean }>(
    `mutation AttributeAssistantImport($token: String!, $compendiumId: UUID!) {
       attributeAssistantImport(token: $token, compendiumId: $compendiumId)
     }`,
    { token, compendiumId },
  );
  return data.attributeAssistantImport;
}
