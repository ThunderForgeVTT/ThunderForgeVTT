# Contract: screens

## The question (`DepictedAsField`)

A group labelled "Is the character a woman, a man or something else?" with
three radio buttons, **Woman**, **Man**, **Something else**; none chosen
until answered. Something else shows a text field, "In your own words
(optional)", 60 characters. When the description disagrees, a status line
under it carries the notice (contracts/graphql.md) and blocks nothing.

## Drawing a sheet (Generate dialog)

Short description, the question, then **Clothes and pose (optional)** with
the hint "What they wear and how they stand. Leave places and scenes for
later pictures: whatever is on the sheet comes back in them." Generate is
off until the description is written and the question answered. For every
other target the box stays "Describe the picture" and required.

## Reference sheet panel

The same question under the short description, showing the saved answer.
Drawing starts from what the panel shows. For a sheet with no answer, a line
says "Not answered yet, so pictures may guess." Save keeps the description
and the answer together, without a new version. Uploading waits for both.
