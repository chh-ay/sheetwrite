/**
 * The home page's grids: the first sheet comes alive, and each scene when the
 * reader comes near it. home.ts loads this module after the page.
 */
import "@sheetwrite/core/styles.css";
import { whenStylesReady } from "@docs/lib/styles-ready.js";
import { initSheetwrite } from "@sheetwrite/core";

import { installCharts } from "../lib/addons.js";
import { loadCellCodeFont } from "./code-font.js";
import { FirstSheet } from "./first-sheet.js";
import { followEdit } from "./follow-edit.js";
import { part, type StartScene } from "./page-sheet.js";

/** A scene starts this far before it is on the screen. */
const NEAR = "600px";

const SCENES: Readonly<Record<string, () => Promise<StartScene>>> = {
  "#canvas": () => import("./canvas.js").then((scene) => scene.startCanvas),
  "#reports": () => import("./report.js").then((scene) => scene.startReport),
  "#file": () => import("./excel-file.js").then((scene) => scene.startExcelFile),
  "#people": () => import("./people.js").then((scene) => scene.startPeople),
  "#million": () => import("./million-rows.js").then((scene) => scene.startMillionRows),
};

function start_scenes_when_near(home: HTMLElement): void {
  for (const [selector, load] of Object.entries(SCENES)) {
    const section = part<HTMLElement>(home, selector);
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        void load().then((start) => start(section));
      },
      { rootMargin: NEAR },
    );
    observer.observe(section);
  }
}

export async function startSheets(home: HTMLElement): Promise<void> {
  await Promise.all([
    document.fonts.ready,
    loadCellCodeFont(),
    whenStylesReady(),
    initSheetwrite(),
  ]);
  await installCharts();
  const sheet = new FirstSheet(home);
  followEdit(part(home, "#follow"), sheet);
  // The text of the first paint gives way to the cells; it stays for screen readers and search engines.
  part(home, ".start").toggleAttribute("data-running", true);
  sheet.onPlanChange(() => {
    part(home, ".start .speaks").textContent = sheet.sentence;
  });
  start_scenes_when_near(home);
}
