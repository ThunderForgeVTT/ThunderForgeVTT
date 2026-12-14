# Specification Quality Checklist: AI Assistants Through MCP, Generated From GraphQL

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-14
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Clarified 2026-12-14 (five questions, each answered with the
  recommendation): source material through a link into the browser book
  import, spec 049 unchanged (FR-034, FR-035); two per-world Owner
  switches, players' and Game Masters' assistants, on by default (FR-027);
  no deletion in version 1 (FR-012, SC-011); access renews quietly and a
  connection ends after 90 days unused (FR-024); every signed-in account
  behind the operator's runtime switch, on for the hosted instance and
  off for self-hosted (FR-030). The owner's supporter-tier direction is
  recorded as out of scope with room left for it: one access gate
  (FR-041) and storage measured per account (FR-042, SC-010).
- Owner decision 2026-12-14, recorded in Clarifications, supersedes Q2's
  defaults: four per-world capabilities set by the world's Game Masters
  (players connect, players write and Game Masters' character writing off
  until turned on; Game Masters connect on), each turned off within 5 s
  (FR-025, FR-026, FR-027, SC-006).
- GraphQL and MCP are named because the owner's requirement is about them:
  the tools must be generated from the GraphQL schema, and MCP is the
  protocol patrons' assistants speak. They are the feature, not an
  implementation choice. The shared crates in Assumptions are a dependency
  note for the plan, per the contribute-back rule.
- References to specs 049, 051, 104, 105 and 106 and to the play-pause
  surface test name the project's own decisions and validation.
- The authorisation-server side (client registration, consent, issuing and
  revoking access) was not found in the shared crates (`mbr-auth-*` cover
  bearer verification and protected-resource metadata, `mbr-mcp-http`
  serving); the plan should propose it upstream.
