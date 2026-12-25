import "@sheetwrite/svelte/styles.css";
import { mount as mountComponent, unmount } from "svelte";

import type { MountStackApp } from "../stack-apps.js";
import Shopping from "./Shopping.svelte";

export const mount: MountStackApp = (host, theme) => {
  const props = $state({ theme });
  const app = mountComponent(Shopping, { target: host, props });
  return {
    setTheme: (next) => {
      props.theme = next;
    },
    unmount: () => void unmount(app),
  };
};
