import type { Component } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { SiteTopbar } from "../../components/SiteTopbar.js";
import { PackageCommand } from "../../islands/content.js";
import { Island } from "../../islands/Island.js";
import { BackToShowcases, EMBED_SCRIPT } from "../layout/ShowcasePage.js";
import type { StackAppId } from "./stack-apps.js";
import { STACK_APPS, StackGuide } from "./StackGuide.js";

import stylesheet from "../../styles/showcases/stack.css?url";
import targetsStylesheet from "../../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const stackLinks = [targetsStylesheet, layoutStylesheet, stylesheet].map((href) => ({
  rel: "stylesheet",
  href,
}));

/**
 * A page under "Does it fit our stack?": the sentence it proves, the app that
 * proves it, and how to put it in the reader's own app. The app's file opens
 * over the sheet when the reader asks for it. Server only, except for the
 * guide's island, which starts the app.
 */
export function StackPage(props: {
  readonly app: StackAppId;
  /** The framework's name. */
  readonly name: string;
  readonly Code: Component;
}) {
  const { claim, file, packages } = STACK_APPS[props.app];
  const Code = props.Code;
  return (
    <div class="sw-showcase" data-showcase={props.app}>
      <script innerHTML={EMBED_SCRIPT} />
      <SiteTopbar pathname={`/showcases/${props.app}/`} />
      <main class="sw-stack-page" id="main-content">
        <div class="sw-stack-page__screen">
          <header class="sw-stack-page__head">
            <BackToShowcases />
            <h1>{claim}</h1>
          </header>
          <div class="sw-stack" data-app={props.app}>
            <Island component={StackGuide} name="stack-guide" props={{ app: props.app }} />
            <div class="sw-stack__app" id="stack-app" />
            <aside aria-label={file} class="sw-stack__code" hidden id="stack-code">
              <button aria-label="Close the code" type="button">
                <Icon name="close" />
              </button>
              <div class="sw-stack__file" tabindex="-1">
                <Code />
              </div>
            </aside>
          </div>
        </div>
        <section class="sw-stack-page__install">
          <h2>Put it in your {props.name} app</h2>
          <PackageCommand packages={packages} />
          <a class="sw-link-arrow" href={`/docs/frameworks/${props.app}/`}>
            Read the {props.name} guide
            <Icon name="arrow-right" />
          </a>
        </section>
      </main>
    </div>
  );
}
