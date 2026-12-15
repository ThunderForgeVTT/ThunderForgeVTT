// Spec 107 FR-013: the words of the AI-assisted tag, apart from its
// component so the label can be tested and reused without React.

/** A person as the tag names them. */
export interface AiAssistedPerson {
  id: string;
  displayName: string;
}

/** The `aiAssisted` field as the server answers it (spec 107). */
export interface AiAssistedTagData {
  client: string;
  lastClient?: string | null;
  assistedFor?: AiAssistedPerson | null;
  editedBy: AiAssistedPerson[];
  firstAt: string;
}

/** The badge's own words: who wrote it with what, or who has edited it. */
export function aiAssistedLabel(tag: AiAssistedTagData): string {
  const lastEditor = tag.editedBy[tag.editedBy.length - 1];
  if (lastEditor) return `AI-assisted, edited by ${lastEditor.displayName}`;
  const via = `AI-assisted, via ${tag.lastClient ?? tag.client}`;
  return tag.assistedFor ? `${via}, for ${tag.assistedFor.displayName}` : via;
}
