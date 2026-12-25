import type { Component } from "solid-js";

import { SiteTopbar } from "../../components/SiteTopbar.js";
import { Island } from "../../islands/Island.js";
import { BackToShowcases, EMBED_SCRIPT } from "../layout/ShowcasePage.js";
import type { StackAppId } from "./stack-apps.js";
import { StackApp } from "./StackApp.js";

import picturesStylesheet from "../../styles/showcases/stack-pictures.css?url";
import stylesheet from "../../styles/showcases/stack.css?url";
import targetsStylesheet from "../../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const stackLinks = [targetsStylesheet, layoutStylesheet, stylesheet, picturesStylesheet].map(
  (href) => ({
    rel: "stylesheet",
    href,
  }),
);

/** A page under "Does it fit our stack?": a small app, and its code. */
export function StackPage(props: {
  readonly app: StackAppId;
  readonly title: string;
  readonly text: string;
  readonly Code: Component;
}) {
  const Code = props.Code;
  return (
    <div class="sw-showcase" data-showcase={props.app}>
      <script innerHTML={EMBED_SCRIPT} />
      <SiteTopbar pathname={`/showcases/${props.app}/`} />
      <main class="sw-stack-page" id="main-content">
        <div class="sw-stack-page__screen">
          <header class="sw-stack-page__head">
            <BackToShowcases />
            <h1>{props.title}</h1>
            <p>{props.text}</p>
          </header>
          <div class="sw-stack" data-app={props.app}>
            <Island component={StackApp} name="stack-app" props={{ app: props.app }} />
          </div>
        </div>
        <section aria-labelledby="showcase-code-title" class="sw-stack-page__code">
          <h2 class="sw-visually-hidden" id="showcase-code-title">
            Code
          </h2>
          <Code />
        </section>
      </main>
    </div>
  );
}
