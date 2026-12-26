import { expect, test, type Page } from "@playwright/test";

/** The catalogue is filled with the same forty books before every run. */
const onTheShelf = "The Salt Path";
const lentOut = "Island Dreams";

async function openBook(page: Page, title: string) {
  await page.goto("/");
  await page.getByRole("searchbox", { name: "Search the catalogue" }).fill(title);
  await page.keyboard.press("Enter");
  await page.getByRole("link", { name: title }).click();
  await expect(page.getByRole("heading", { level: 1, name: title })).toBeVisible();
}

/** Each check gets a reader of its own, so that the checks can run side by side. */
async function signInAsNewReader(page: Page) {
  const reader = await page.request.post("/test-support/readers");
  expect(reader.ok()).toBe(true);
  const { card, pin } = (await reader.json()) as { card: string; pin: string };

  await page.goto("/sign-in");
  await page.getByLabel("Library card").fill(card);
  await page.getByLabel("PIN").fill(pin);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("link", { name: "My loans" })).toBeVisible();
}

test.describe("the catalogue", () => {
  test("finds a book by a part of its title", async ({ page }) => {
    await page.goto("/");
    await page.getByRole("searchbox", { name: "Search the catalogue" }).fill("salt");
    await page.keyboard.press("Enter");

    await expect(page.getByRole("link", { name: onTheShelf })).toBeVisible();
  });

  test("says where a book stands", async ({ page }) => {
    await openBook(page, onTheShelf);

    await expect(page.getByText("On the shelf, first floor")).toBeVisible();
  });

  test("keeps the search in the address", async ({ page }) => {
    await page.goto("/?q=island");

    await expect(page.getByRole("searchbox", { name: "Search the catalogue" })).toHaveValue(
      "island",
    );
    await expect(page.getByRole("link", { name: lentOut })).toBeVisible();
  });
});

test.describe("reservations", () => {
  test("asks a guest to sign in first", async ({ page }) => {
    await openBook(page, lentOut);
    await page.getByRole("button", { name: "Reserve" }).click();

    await expect(page).toHaveURL(/\/sign-in\?next=/);
  });

  test.only("puts a reader into the queue for a book that is lent out", async ({ page }) => {
    await signInAsNewReader(page);
    await openBook(page, lentOut);
    await page.getByRole("button", { name: "Reserve" }).click();

    await expect(page.getByRole("status")).toContainText("We'll write to you when it is back");
    await page.getByRole("link", { name: "My loans" }).click();
    await expect(page.getByRole("listitem").filter({ hasText: lentOut })).toContainText(
      "Reserved",
    );
  });

  test("lets a reader leave the queue again", async ({ page }) => {
    await signInAsNewReader(page);
    await openBook(page, lentOut);
    await page.getByRole("button", { name: "Reserve" }).click();
    await page.getByRole("button", { name: "Cancel the reservation" }).click();

    await expect(page.getByRole("button", { name: "Reserve" })).toBeVisible();
  });

  test("offers no reservation for a book on the shelf", async ({ page }) => {
    await signInAsNewReader(page);
    await openBook(page, onTheShelf);

    await expect(page.getByRole("button", { name: "Reserve" })).toHaveCount(0);
  });
});

test.describe("the reader's card", () => {
  test("shows the barcode for the desk", async ({ page }) => {
    await signInAsNewReader(page);
    await page.goto("/card");

    await expect(page.getByRole("img", { name: "Barcode of your card" })).toBeVisible();
  });

  test("copies the card number", async ({ page, context, browserName }) => {
    test.skip(browserName !== "chromium", "Only Chromium lets a test read the clipboard");
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await signInAsNewReader(page);
    await page.goto("/card");
    await page.getByRole("button", { name: "Copy the number" }).click();

    const copied = await page.evaluate(() => navigator.clipboard.readText());
    expect(copied).toMatch(/^\d{10}$/);
  });

  // The museum's gate has no test mode yet, so the pass can't be scanned from here. The museum
  // promised one for the spring: https://tracker.tidemark-library.example/issues/214
  test.skip("opens the gate of the town museum", async ({ page }) => {
    await signInAsNewReader(page);
    await page.goto("/card/museum");
    await page.getByRole("button", { name: "Show the pass" }).click();

    await expect(page.getByRole("status")).toContainText("Welcome to the museum");
  });
});
