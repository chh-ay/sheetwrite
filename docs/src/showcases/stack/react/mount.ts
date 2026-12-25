import "@sheetwrite/react/styles.css";
import { createElement } from "react";
import { createRoot } from "react-dom/client";

import type { MountStackApp } from "../stack-apps.js";
import { GRID_READY } from "./Chart.js";
import { Planner } from "./Planner.js";

export const mount: MountStackApp = (host, theme, onGrid) => {
  host.addEventListener(GRID_READY, (event) => onGrid((event as CustomEvent).detail));
  const root = createRoot(host);
  root.render(createElement(Planner, { theme }));
  return {
    setTheme: (next) => root.render(createElement(Planner, { theme: next })),
    unmount: () => root.unmount(),
  };
};
