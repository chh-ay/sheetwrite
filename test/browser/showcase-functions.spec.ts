import { expect, test } from "./fixtures.js";

test("every family calculates; only links to other workbooks show #REF!", async ({ page }) => {
  await page.goto("/showcases/functions/");
  const family_result = page.getByTestId("functions-family-result");
  const pick_family = async (family: string) => {
    await page.getByRole("combobox", { name: "Family" }).click();
    await page.getByRole("option", { name: family, exact: true }).click();
  };
  await expect(page.getByTestId("function-result-DEC2HEX")).toHaveText("7EA", { timeout: 30_000 });
  // Changing an input recalculates the family.
  await page.getByRole("textbox", { name: "Number in B2" }).fill("255");
  await page.getByRole("button", { name: "Set B2" }).click();
  await expect(page.getByTestId("function-result-DEC2HEX")).toHaveText("FF");

  for (const family of [
    "Engineering",
    "Financial",
    "Statistics",
    "Information",
    "Math & text",
    "Lookup",
    "Regex",
  ]) {
    await pick_family(family);
    await expect(family_result, family).toHaveText(/^\d+ functions, all calculated$/);
  }
  await pick_family("Links");
  await expect(family_result).toContainText("Cell shows #REF!");
});
