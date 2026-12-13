import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  seatPlayer,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 3: the Game Master
 * and the player each get their own home.
 *
 * A player's home leads with their character and the recap written for
 * them; the Game Master's notes stay theirs; the Game Master can see the
 * world as that player, with changes off, and come back.
 */
test.describe("world views: homes", () => {
  test("a player's home is about their character, and the Game Master can see it", async ({
    page,
    browser,
  }) => {
    test.setTimeout(180_000);
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Homes ${uniqueSuffix()}`,
    );
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2ehomes",
    );

    try {
      await seatPlayer(page, player, worldId, "Wren");
      const secret = `The GM's own plan ${uniqueSuffix()}`;
      const saved = await graphql<{ errors?: unknown }>(
        page,
        `
          mutation ($input: UpdateWorldSessionNotesInput!) {
            updateWorldSessionNotes(input: $input) {
              id
            }
          }
        `,
        { input: { worldId, notes: secret } },
      );
      expect(saved.errors).toBeUndefined();

      await test.step("the player's home leads with their character", async () => {
        await player.goto(`/world/${worldId}`);
        await expect(player.getByTestId("player-card-name")).toHaveText(
          "Wren",
          { timeout: 20_000 },
        );
        const nav = player.getByTestId("world-sidebar-nav");
        await expect(nav.getByTestId("world-nav-character")).toBeVisible();
        await expect(nav.getByTestId("world-nav-carry")).toBeVisible();
        await expect(nav.getByTestId("world-nav-system-settings")).toHaveCount(
          0,
        );
        await expect(player.getByTestId("players-recap-empty")).toBeVisible();
        await expect(
          player.getByTestId("player-card-open-sheet"),
        ).toHaveAttribute("href", /\/actor\/[0-9a-f-]+\/view$/);
      });

      await test.step("the Game Master writes the recap; the player reads it, not the notes", async () => {
        await page.goto(`/world/${worldId}`);
        const recap = page.getByTestId("players-recap-panel");
        await recap.getByTestId("players-recap-edit").click();
        await recap
          .getByTestId("players-recap-editor")
          .locator(".cm-content")
          .click();
        await page.keyboard.type("You reached Ravenhold at dusk.");
        await recap.getByTestId("players-recap-save-button").click();
        await expect(recap.getByText("Saved.")).toBeVisible({
          timeout: 10_000,
        });

        await player.goto(`/world/${worldId}`);
        await expect(player.getByTestId("players-recap-rendered")).toHaveText(
          "You reached Ravenhold at dusk.",
          { timeout: 20_000 },
        );
        await player.goto(`/world/${worldId}/overview`);
        await expect(player.getByTestId("world-dashboard-grid")).toBeVisible({
          timeout: 20_000,
        });
        await expect(player.getByText(secret)).toHaveCount(0);
        await expect(player.getByTestId("session-notes-panel")).toHaveCount(0);
      });

      await test.step("what the character carries has its own address", async () => {
        await player.goto(`/world/${worldId}/carry`);
        await expect(player.getByTestId("player-carry-empty")).toContainText(
          "Wren carries nothing yet.",
          { timeout: 20_000 },
        );
      });

      await test.step("the Game Master sees as the player, changes off, and comes back", async () => {
        await page.goto(`/world/${worldId}`);
        const control = page.getByTestId("view-as-control");
        await expect(control.getByTestId("view-as-start")).toBeEnabled({
          timeout: 20_000,
        });
        await control.getByTestId("view-as-start").click();

        await expect(page.getByTestId("view-as-banner")).toBeVisible({
          timeout: 20_000,
        });
        await expect(page.getByTestId("player-card-name")).toHaveText("Wren", {
          timeout: 20_000,
        });
        await expect(page.getByText(secret)).toHaveCount(0);

        // Every change is refused while seeing as a player.
        const viewedUser = await page.evaluate(
          () =>
            (
              JSON.parse(sessionStorage.getItem("tf:view-as") ?? "{}") as {
                userId?: string;
              }
            ).userId ?? "",
        );
        const csrf = (await page.context().cookies()).find(
          (cookie) => cookie.name === "csrf_token",
        )?.value;
        const response = await page.request.post("/api/graphql", {
          headers: {
            "Content-Type": "application/json",
            ...(csrf ? { "x-csrf-token": csrf } : {}),
            "x-tf-view-as": viewedUser,
          },
          data: {
            query: `mutation ($w: UUID!) { updateWorldPlayersRecap(worldId: $w, recap: "x") { id } }`,
            variables: { w: worldId },
          },
        });
        const refused = (await response.json()) as {
          errors?: { message: string }[];
        };
        expect(refused.errors?.[0]?.message).toContain("changes are off");

        await page.getByTestId("view-as-exit").click();
        await expect(page.getByTestId("view-as-banner")).toHaveCount(0, {
          timeout: 20_000,
        });
        await expect(page.getByTestId("view-as-control")).toBeVisible({
          timeout: 20_000,
        });
        await expect(
          page
            .getByTestId("world-sidebar-nav")
            .getByTestId("world-nav-character"),
        ).toHaveCount(0);
      });
    } finally {
      await player.context().close();
    }
  });
});
