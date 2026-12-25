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
};

/** The site's colours, with large text and high rows; a phone has no room for large text. */
function calm_theme(element: HTMLElement): Partial<Theme> {
  const theme = siteGridTheme(element);
  if (innerWidth < 700) return { ...theme, rowHeight: 32, headerHeight: 32 };
  const font = String(theme.font).replace("13px", "15px");
  return { ...theme, font, rowHeight: 36, headerHeight: 36 };
}

/** The café's and the family's sheets are full of numbers, so their text is small. */
const app_theme = (app: StackAppId, element: HTMLElement): Partial<Theme> =>
  app === "vue" || app === "svelte" ? siteGridTheme(element) : calm_theme(element);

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
    const stop_theme = observeSiteTheme(() => running?.setTheme(app_theme(props.app, element)));
    onCleanup(() => {
      is_gone = true;
      stop_theme();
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
