import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import type { Theme } from "@sheetwrite/core";
import { createSignal, onCleanup, onMount } from "solid-js";

import { errorText } from "../../lib/errors.js";
import { observeSiteTheme } from "../../lib/site-theme.js";
import { ActionError } from "../../lib/use-action.js";
import type { MountStackApp, StackAppId } from "./stack-apps.js";

const MOUNTS: Readonly<Record<StackAppId, () => Promise<{ mount: MountStackApp }>>> = {
  react: () => import("./react/mount.js"),
  vue: () => import("./vue/mount.js"),
  svelte: () => import("./svelte/mount.svelte.js"),
  vanilla: () => import("./vanilla/mount.js"),
  weather: () => import("./weather/mount.js"),
  bakery: () => import("./bakery/mount.js"),
  flats: () => import("./flats/mount.js"),
  league: () => import("./league/mount.js"),
  flowers: () => import("./flowers/mount.js"),
  signups: () => import("./signups/mount.js"),
  ice: () => import("./ice/mount.js"),
  lisbon: () => import("./lisbon/mount.js"),
  shopping: () => import("./shopping/mount.js"),
};

const PHONE = "(max-width: 43.999rem)";

/** The site's colours, with large text and high rows; a phone has no room for large text. */
function calm_theme(element: HTMLElement): Partial<Theme> {
  const theme = siteGridTheme(element);
  if (matchMedia(PHONE).matches) return { ...theme, rowHeight: 32, headerHeight: 32 };
  const font = String(theme.font).replace("13px", "15px");
  return { ...theme, font, rowHeight: 36, headerHeight: 36 };
}

/** The React page's list has large text; the others' sheets are full of numbers. */
const app_theme = (app: StackAppId, element: HTMLElement): Partial<Theme> =>
  app === "react" ? calm_theme(element) : siteGridTheme(element);

/** Starts the framework's app in its place on the page. */
export function StackApp(props: { readonly app: StackAppId }) {
  const [error, set_error] = createSignal<string | null>(null);
  let host: HTMLDivElement | undefined;

  onMount(() => {
    const element = host;
    if (element === undefined) return;
    let is_gone = false;
    let running: ReturnType<MountStackApp> | undefined;
    MOUNTS[props.app]()
      .then(({ mount }) => {
        if (!is_gone) running = mount(element, app_theme(props.app, element));
      })
      .catch((cause: unknown) => set_error(errorText(cause)));
    const set_theme = () => running?.setTheme(app_theme(props.app, element));
    const stop_theme = observeSiteTheme(set_theme);
    const phone = matchMedia(PHONE);
    phone.addEventListener("change", set_theme);
    onCleanup(() => {
      is_gone = true;
      stop_theme();
      phone.removeEventListener("change", set_theme);
      running?.unmount();
    });
  });

  return (
    <>
      <div class="sw-stack__app" ref={(element) => (host = element)} />
      <ActionError error={error()} />
    </>
  );
}
