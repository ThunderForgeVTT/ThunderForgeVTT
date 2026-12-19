# Architecture

This folder describes how ThunderForge's parts fit together, one feature area per
document, with diagrams. It is for people changing the code. Decisions and their
reasons live in the ADRs (`docs/adrs/`); these documents describe what the code does
today, and point at the ADRs for why.

## Conventions

- **One feature area per file**, named after the area in kebab case
  (`assistants-mcp-graphql.md`). Add a row to the index below when you add one.
- **A header on every document:** the date it was written or last checked, and the
  commit it was last verified against. When you check a document against newer code,
  update both.
- **Diagrams are Mermaid**, in fenced `mermaid` blocks, so they render on GitHub and
  Forgejo and diff as text. Use `flowchart` or `sequenceDiagram`. Quote labels that hold
  punctuation, keep HTML out of labels, and keep each diagram under about 25 nodes. Two
  small diagrams are better than one large one.
- **Every diagram is followed by "Where this lives"**: the files, and the function or
  type names, that each box and arrow comes from. A reader must be able to check every
  claim against the code. If a box has no file behind it, it does not belong in the
  diagram.
- **Ground truth is the code and the ADRs**, not memory or plans. Where the code and an
  ADR disagree, say so in the document and name both.
- **Hazards and gaps are written down, not fixed here.** A document may list where a
  guard is missing; the fix is its own change.
- Check that a diagram renders before committing it, for example with
  `npx -y @mermaid-js/mermaid-cli -i diagram.mmd -o diagram.svg`.

## Index

| Area | Document | Covers | Last verified |
|---|---|---|---|
| AI assistants | [assistants-mcp-graphql.md](assistants-mcp-graphql.md) | The MCP endpoint, its OAuth authorisation server, tools generated from GraphQL, the call path, and where assistants can differ from the web app | 2026-12-19, `32f326b8` |
