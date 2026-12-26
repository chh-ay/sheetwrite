import "@sheetwrite/vue/styles.css";
import { createApp, h, shallowRef } from "vue";

import { siteColorScheme } from "../../site-grid-theme.js";
import type { MountStackApp } from "../stack-apps.js";
import { CafeWeek } from "./CafeWeek.js";

export const mount: MountStackApp = (host, theme) => {
  const current = shallowRef(theme);
  // As in stack.css: under this width, a half hour's column has no room for a number.
  const small = matchMedia("(max-width: 71.999rem)");
  const is_small = shallowRef(small.matches);
  const follow = () => {
    is_small.value = small.matches;
  };
  small.addEventListener("change", follow);
  const app = createApp(() =>
    h(CafeWeek, {
      key: String(is_small.value),
      theme: current.value,
      isDark: siteColorScheme() === "dark",
      isSmall: is_small.value,
    }),
  );
  app.mount(host);
  return {
    setTheme: (next) => {
      current.value = next;
    },
    unmount: () => {
      small.removeEventListener("change", follow);
      app.unmount();
    },
  };
};
