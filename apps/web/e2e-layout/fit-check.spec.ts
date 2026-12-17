import { expect, test, type Page } from "@playwright/test";
import { expectFits } from "@thunderforge/layout-fit";
import { installMock } from "./mock/server";

/**
 * Spec 104: the fit check proves itself on a real page (quickstart scenarios
 * 1 and 3, and US3's self-explaining report). Each case plants something in
 * the rendered sign-in page and asserts what the check says about it.
 */

async function openLogin(page: Page, width: number) {
  await page.setViewportSize({ width, height: 844 });
  await installMock(page, {
    content: "ordinary",
    role: "signed-out",
    onUnanswered: (what) => {
      throw new Error(what);
    },
  });
  await page.goto("/login");
  await page.waitForLoadState("networkidle");
  await expect(page.locator("main").first()).toBeVisible();
}

const plant = (page: Page, html: string) =>
  page.evaluate((markup) => {
    const holder = document.createElement("div");
    holder.innerHTML = markup;
    document
      .querySelector("main")
      ?.prepend(holder.firstElementChild as Element);
  }, html);

const screen = { route: "/login", width: 390, theme: "light" };

test("a planted 2000px element fails, named, with its box", async ({
  page,
}) => {
  await openLogin(page, 390);
  await plant(
    page,
    '<div data-testid="planted" style="min-width:2000px;height:20px"></div>',
  );
  const error = await expectFits(page, {
    screen,
    rules: ["sideways-scroll", "past-edge"],
  }).catch((e: Error) => e);
  expect(error).toBeInstanceOf(Error);
  const message = (error as Error).message;
  expect(message).toContain("sideways-scroll · /login · 390px · light");
  expect(message).toMatch(
    /past-edge · \/login · 390px · light\n\s+\[data-testid="planted"\] @ \d+,\d+ 2000×20/,
  );
  expect(message).toContain("makes the page too wide");
});

test("a 2000px element wider than the screen passes at 2560", async ({
  page,
}) => {
  await openLogin(page, 2560);
  await plant(
    page,
    '<div data-testid="planted" style="min-width:2000px;height:20px"></div>',
  );
  await expectFits(page, {
    screen: { ...screen, width: 2560 },
    rules: ["sideways-scroll", "past-edge"],
  });
});

test("a wide table inside a scroll container is not an overflow", async ({
  page,
}) => {
  await openLogin(page, 390);
  await plant(
    page,
    '<div style="overflow-x:auto;max-width:100%"><table style="min-width:1600px"><tr><td>wide</td><td>table</td></tr></table></div>',
  );
  await expectFits(page, {
    screen,
    rules: ["sideways-scroll", "past-edge", "clipped-text"],
  });
});

test("two overlapping controls are both named", async ({ page }) => {
  await openLogin(page, 390);
  await plant(
    page,
    '<div style="position:relative;height:60px"><button data-testid="first" style="position:absolute;left:10px;top:0;width:120px;height:40px">One</button><button data-testid="second" style="position:absolute;left:60px;top:10px;width:120px;height:40px">Two</button></div>',
  );
  const error = await expectFits(page, { screen, rules: ["overlap"] }).catch(
    (e: Error) => e,
  );
  const message = (error as Error).message;
  expect(message).toContain('[data-testid="first"]');
  expect(message).toContain('overlaps [data-testid="second"]');
  expect(message).toMatch(/share 70×30px/);
});

test("what a closed details holds is not measured; opened, it is", async ({
  page,
}) => {
  await openLogin(page, 390);
  // Chrome reports the hidden content's boxes stacked at the summary.
  await plant(
    page,
    '<div><details data-testid="panel"><summary>Panel</summary><button data-testid="inside" style="width:200px;height:40px">Inside</button></details><button data-testid="after" style="width:200px;height:40px">After</button></div>',
  );
  await expectFits(page, { screen, rules: ["overlap", "tap-size"] });
  await page.getByTestId("panel").evaluate((d) => {
    (d as HTMLDetailsElement).open = true;
  });
  await expectFits(page, { screen, rules: ["overlap", "tap-size"] });
});

test("text cut by an ellipsis without its full text fails; with a title it passes", async ({
  page,
}) => {
  await openLogin(page, 390);
  const long = "Ashenvalethornlanternhollowembercrownmiregalerook".repeat(2);
  await plant(
    page,
    `<p data-testid="cut" style="width:120px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${long}</p>`,
  );
  const error = await expectFits(page, {
    screen,
    rules: ["clipped-text"],
  }).catch((e: Error) => e);
  expect((error as Error).message).toContain('[data-testid="cut"]');
  await page.evaluate(() =>
    document
      .querySelector('[data-testid="cut"]')
      ?.setAttribute("title", "full"),
  );
  await expectFits(page, { screen, rules: ["clipped-text"] });
});

test("a cramped 16px control fails tap size", async ({ page }) => {
  await openLogin(page, 390);
  await plant(
    page,
    '<div><button data-testid="tiny" style="width:16px;height:16px;padding:0"></button><button style="width:40px;height:40px">x</button></div>',
  );
  const error = await expectFits(page, { screen, rules: ["tap-size"] }).catch(
    (e: Error) => e,
  );
  expect((error as Error).message).toMatch(
    /\[data-testid="tiny"\][^\n]*\n\s+16×16px, under 24×24/,
  );
});
