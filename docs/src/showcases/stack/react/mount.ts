import "@sheetwrite/react/styles.css";
import type { Theme } from "@sheetwrite/core";
import { createElement } from "react";
import { createRoot } from "react-dom/client";

import type { MountStackApp } from "../stack-apps.js";
import { Revenue } from "./Revenue.js";

/** Four columns have room for larger text. */
const calm = (theme: Partial<Theme>): Partial<Theme> => ({
  ...theme,
  font: String(theme.font).replace("13px", "15px"),
  rowHeight: 36,
  headerHeight: 36,
});

export const mount: MountStackApp = (host, theme) => {
  const root = createRoot(host);
  root.render(createElement(Revenue, { theme: calm(theme) }));
  return {
    setTheme: (next) => root.render(createElement(Revenue, { theme: calm(next) })),
    unmount: () => root.unmount(),
  };
};
