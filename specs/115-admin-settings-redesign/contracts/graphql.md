# Contract: Admin GraphQL (spec 115)

All on `/api/admin/graphql`, all refused unless the caller is an
administrator (`admin_user`). Nothing here is on the public endpoint.

## Changed

```graphql
type ResolvedSetting {
  # ...existing fields...
  "The admin section this setting lives in (research R2)."
  section: String!
}

type ResolvedSetting {
  # ...existing fields...
  "The declared default (FR-019, FR-026). Null for a secret or when there is none."
  defaultValue: String
}

type InstanceSettingChange {
  # ...existing fields...
  "Shared by every change one Apply made; null for a one-key write."
  changeSetId: UUID
}

extend type Mutation {
  "Spec 040 one-key write, unchanged. Records changeSetId = null."
  updateInstanceSetting(key: String!, value: String): ResolvedSetting!

  "Existing; candidate overlays unsaved values for this one test."
  sendTestMail(to: String!, candidate: [SettingValueInput!]): TestMailResult!
  testStorageConnection(candidate: [SettingValueInput!]): StorageConnectionReport!

  "New (FR-020): fetch a candidate provider's discovery or authorization endpoint. Stores nothing."
  "As built: async-graphql's casing makes it testOauthProvider, beside updateOauthProvider, and it takes that mutation's own id and input types."
  testOauthProvider(providerId: UUID!, candidate: GraphQLOAuthProviderConfigInput!): ProviderTestResult!
}

type ProviderTestResult { reachable: Boolean!, reason: String }
```

## New

```graphql
input SettingValueInput { key: String!, value: String }   # null clears

type FeatureNeed { capability: String!, sentence: String! }

type AdminFeature {
  id: String!
  switchKey: String!
  name: String!
  description: String!
  on: Boolean!
  source: SettingSource!          # DEFAULT | INSTANCE | ENVIRONMENT
  fixedBy: String                 # variable that fixed the switch
  lockedOffBy: String             # e.g. "TELEMETRY=false"
  needs: [String!]!               # card ids
  needsUnmet: [FeatureNeed!]!
  whenOn: String!
  whenOff: String!
  sections: [String!]!
  guidedSetup: String
  setupCompleted: Boolean!
}

type ApplyRefusal { key: String!, reason: String! }

type ApplyResult {
  applied: Boolean!
  changeSetId: UUID
  settings: [ResolvedSetting!]!
  alsoTurnedOn: [String!]!        # card ids switched on as dependencies
  refusals: [ApplyRefusal!]!      # non-empty => nothing written
}

enum AttentionKind { CAPABILITY_GAP MODERATION_DEADLINE LEGAL_ENQUIRY FEEDBACK_UNSENT MAIL_UNDELIVERED }

type AttentionItem {
  kind: AttentionKind!
  count: Int!
  earliestDeadline: DateTime
  sentence: String!
  section: String!
  anchor: String
}

enum HealthPartKind { DATABASE STORAGE MAIL TELEMETRY }
enum HealthState { OK FAILING OFF TIMED_OUT }

type HealthPart {
  part: HealthPartKind!
  state: HealthState!
  checkedAt: DateTime!
  sentence: String!
}

extend type Query {
  adminFeatures: [AdminFeature!]!
  adminAttention: [AttentionItem!]!     # ordered: deadline, then kind
  adminHealth: [HealthPart!]!           # each part <= 3 s, never waits longer
}

extend type Mutation {
  """
  Validate every change, then write all Row-backed changes and their records
  in one transaction with one changeSetId, or nothing. Switching a feature
  card's switch on also switches on its `needs` closure (alsoTurnedOn).
  Refused per key: undeclared, fixed by the environment, invalid, a
  manifest- or access-policy-backed key, a needed card locked off, an unmet
  capability.
  """
  applyInstanceSettings(changes: [SettingValueInput!]!): ApplyResult!
}
```

## Served config (changed)

`GET /telemetry.json` and `/demo/telemetry.json`: body chosen per request.
`{"enabled":false}` while the telemetry gate is closed (admin switch off) or
`TELEMETRY=false`; otherwise as today. `Cache-Control: no-store` unchanged.
