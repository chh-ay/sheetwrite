import "@sheetwrite/react/styles.css";
import type { Theme } from "@sheetwrite/core";
import { type ComponentType, createElement } from "react";
import { createRoot } from "react-dom/client";

import type { MountStackApp } from "../stack-apps.js";

/** Starts a React app that takes the grid's theme. */
export const mountReact =
  (App: ComponentType<{ theme?: Partial<Theme> }>): MountStackApp =>
  (host, theme) => {
    const root = createRoot(host);
    root.render(createElement(App, { theme }));
    return {
      setTheme: (next) => root.render(createElement(App, { theme: next })),
      unmount: () => root.unmount(),
    };
  };
