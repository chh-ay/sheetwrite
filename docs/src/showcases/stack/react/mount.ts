import "@sheetwrite/react/styles.css";
import { createElement } from "react";
import { createRoot } from "react-dom/client";

import type { MountStackApp } from "../stack-apps.js";
import { Shelf } from "./Shelf.js";

export const mount: MountStackApp = (host, theme) => {
  const root = createRoot(host);
  root.render(createElement(Shelf, { theme }));
  return {
    setTheme: (next) => root.render(createElement(Shelf, { theme: next })),
    unmount: () => root.unmount(),
  };
};
