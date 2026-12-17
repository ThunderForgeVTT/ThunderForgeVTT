export interface WikiPage {
  path: string;
  parentPath: string | null;
  title: string;
  hidden: boolean;
  tags: string[];
  aliases: string[];
  relations: { type: string; path: string }[];
  images: string[];
  session: boolean;
  playedOn: string | null;
  content: string;
}
export const DERIVED: number;
export const PNG_BASE64: string;
export function parsePage(path: string, text: string): WikiPage;
export function handWritten(): WikiPage[];
export function wikiPages(): WikiPage[];
