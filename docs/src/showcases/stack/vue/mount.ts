import "@sheetwrite/vue/styles.css";
import { createApp, h, shallowRef } from "vue";

import type { MountStackApp } from "../stack-apps.js";
import { Shifts } from "./Shifts.js";

export const mount: MountStackApp = (host, theme) => {
  const current = shallowRef(theme);
  const app = createApp(() => h(Shifts, { theme: current.value }));
  app.mount(host);
  return {
    setTheme: (next) => {
      current.value = next;
    },
    unmount: () => app.unmount(),
  };
};
