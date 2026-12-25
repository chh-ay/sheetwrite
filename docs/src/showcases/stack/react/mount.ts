import "@sheetwrite/react/styles.css";
import { createElement } from "react";
import { createRoot } from "react-dom/client";

import type { MountStackApp } from "../stack-apps.js";
import { Revenue } from "./Revenue.js";

export const mount: MountStackApp = (host, theme) => {
  const root = createRoot(host);
  root.render(createElement(Revenue, { theme: theme }));
  return {
    setTheme: (next) => root.render(createElement(Revenue, { theme: next })),
    unmount: () => root.unmount(),
  };
};
