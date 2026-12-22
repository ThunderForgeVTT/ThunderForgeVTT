# Contract: The App

All test ids are stable and used by the `shared-connections-*` e2e specs.

## Account Connections page (`/settings/connections#local-ai`)

`apps/web/src/pages/user/connections/LocalAiSuitesSection.tsx`, per key card:

- **Share with a world** button (`data-testid="share-connection-<keyId>"`)
  shown only when the kind declares `shareable` in `kinds.ts` and
  `feature.connection_sharing` is on. Opens `ShareConnectionDialog`
  (lazy): world picker (worlds the person is a member of; worlds with
  sharing off are listed disabled with "The Game Master turned sharing off
  here"), run mode (radio: "Run at once" / "Wait for my approval"), daily
  cap per member (number, empty = no cap), what members may ask for
  (radio: "Their own characters' portraits and tokens" / "Anything they
  may change in the world"), "My own pictures go first" (checkbox, on).
- **Shares** list under the card (`share-row-<shareId>`): world, rules
  summary, Pause/Resume, Edit, Stop (confirm), and "Recent requests"
  (asker, target kind, state, time; no prompt, no picture).

At the top of the page, `WaitingForYouSection`
(`data-testid="shared-requests-waiting"`), shown only while there is one:
each request (`shared-request-<id>`) shows the world, who asked, the
target's name and kind, the description and leave-out text, when it lapses,
and Approve / Decline (with an optional reason, ≤ 300 characters).

## Generate dialog (`apps/web/src/components/images/GenerateImageDialog.tsx`)

- A **Generator** choice (`generator-choice`) when the caller has more than
  one option (own + shares, or several shares): each option shows its
  label and state ("Online", "Offline", "Paused", "Limit reached, resets
  at 18:40", "Not for this picture"). Unavailable options are disabled with
  that text. Own generator is the default; otherwise the last choice for
  that world (`localStorage` key `tf.generator.<worldId>`).
- With a shared generator chosen: one line under the prompt,
  "Made on {sharer}'s computer, which receives your description to draw
  it." (OD1), and, in approval mode, "{sharer} approves each request."
- A job awaiting approval shows "Waiting for {sharer} to approve"; declined
  shows "{sharer} declined: {reason}"; lapsed and sharing-stopped show their
  reason messages.
- The hint for having no generator (spec 112) also names any shared one
  that is offline or paused.

## World Connections page (`/worlds/:id/connections`)

`WorldConnectionsSection` opens to every member (research D10). A member who
is not a Game Master sees only:

- **Shared generators** (`world-connections-shared-generators`): each share
  (`world-share-<id>`) with the sharer's name, model, state for them, rules
  in words, and what they have left today.

A Game Master additionally sees, in the same section, the switch
"Members may share their generators with this world"
(`world-connection-sharing-switch`) and a Stop on every share; and the
existing Discord, lore repository and authoring tools sections, gated as
spec 123 gated them. The world navigation's Connections entry is shown to
every member while image generation and sharing are on, and to Game
Masters as before.

## Profile notices

The two new notice kinds render in the existing notices list:

- `shared_request_waiting`: "{asker} asked your generator for a picture in
  {world}." with a link to the Connections page's waiting list.
- `share_stopped`: "Your generator is no longer shared with {world}: the
  Game Master stopped it." / "…turned sharing off there."
