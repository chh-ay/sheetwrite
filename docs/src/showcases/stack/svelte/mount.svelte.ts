import "@sheetwrite/svelte/styles.css";
import { mount as mountComponent, unmount } from "svelte";

import { siteColorScheme } from "../../site-grid-theme.js";
import type { MountStackApp } from "../stack-apps.js";
import FamilyMonth from "./FamilyMonth.svelte";

const is_dark = () => siteColorScheme() === "dark";

export const mount: MountStackApp = (host, theme) => {
  const isPhone = matchMedia("(max-width: 43.999rem)").matches;
  const props = $state({ theme, isDark: is_dark(), isPhone });
  const app = mountComponent(FamilyMonth, { target: host, props });
  return {
    setTheme: (next) => {
      props.theme = next;
      props.isDark = is_dark();
    },
    unmount: () => void unmount(app),
  };
};
