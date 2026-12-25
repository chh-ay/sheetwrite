import type { Component } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { SiteTopbar } from "../../components/SiteTopbar.js";
import { PackageCommand } from "../../islands/content.js";
import { Island } from "../../islands/Island.js";
import { BackToShowcases, EMBED_SCRIPT } from "../layout/ShowcasePage.js";
import type { StackAppId } from "./stack-apps.js";
import { StackApp } from "./StackApp.js";

import stylesheet from "../../styles/showcases/stack.css?url";
import targetsStylesheet from "../../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const stackLinks = [targetsStylesheet, layoutStylesheet, stylesheet].map((href) => ({
  rel: "stylesheet",
  href,
}));

/** A page under "Does it fit our stack?": a real app, its code, and how to install it. */
export function StackPage(props: {
  readonly app: StackAppId;
  /** The framework's name. */
  readonly name: string;
  readonly title: string;
  readonly text: string;
  readonly packages: string;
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
        <section class="sw-stack-page__code">
          <div>
            <h2>The app’s code</h2>
            <Code />
          </div>
          <aside>
            <h2>In your {props.name} app</h2>
            <PackageCommand packages={props.packages} />
            <a class="sw-link-arrow" href={`/docs/frameworks/${props.app}/`}>
              Read the {props.name} guide
              <Icon name="arrow-right" />
            </a>
          </aside>
        </section>
      </main>
    </div>
  );
}
