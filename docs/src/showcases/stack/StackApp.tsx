import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import { createSignal, onCleanup, onMount } from "solid-js";

import { errorText } from "../../lib/errors.js";
import { observeSiteTheme } from "../../lib/site-theme.js";
import { ActionError } from "../../lib/use-action.js";
import type { MountStackApp, StackAppId } from "./stack-apps.js";

const MOUNTS: Readonly<Record<StackAppId, () => Promise<{ mount: MountStackApp }>>> = {
  react: () => import("./react/mount.js"),
};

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
        if (!is_gone) running = mount(element, siteGridTheme(element));
      })
      .catch((cause: unknown) => set_error(errorText(cause)));
    const stop_theme = observeSiteTheme(() => running?.setTheme(siteGridTheme(element)));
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
