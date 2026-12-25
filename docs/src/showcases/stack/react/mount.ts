import "@sheetwrite/react/styles.css";
import { createElement } from "react";
import { createRoot } from "react-dom/client";

import type { MountStackApp } from "../stack-apps.js";
import { Deals } from "./Deals.js";

export const mount: MountStackApp = (host, theme) => {
  const root = createRoot(host);
  root.render(createElement(Deals, { theme }));
  return {
    setTheme: (next) => root.render(createElement(Deals, { theme: next })),
    unmount: () => root.unmount(),
  };
};
