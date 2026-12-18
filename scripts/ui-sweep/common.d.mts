import type { Page } from "@playwright/test";

/** One fault a check found on the page. */
export interface Finding {
  check: string;
  element: string;
  detail?: string;
}

/**
 * Every layout, colour, alignment and hover-rule check on `page` as it is
 * now, inside `scope` when one is given.
 */
export function run_checks(
  page: Page,
  options: { touch: boolean; theme: string; scope: string | null },
): Promise<Finding[]>;
