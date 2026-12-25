import type { Component } from "solid-js";

import CellPicture from "../../cell/CellPicture.js";
import { Icon } from "../../components/Icon.js";
import { PackageCommand } from "../../islands/content.js";
import { Island } from "../../islands/Island.js";
import { ShowcaseSection } from "../layout/ShowcaseLayout.js";
import { ShowcasePage } from "../layout/ShowcasePage.js";
import { STACK_APPS, type StackAppId } from "./stack-apps.js";
import { StackSteps } from "./StackSteps.js";

import artStylesheet from "../../art/art.css?url";
import stylesheet from "../../styles/showcases/stack.css?url";
import targetsStylesheet from "../../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";
import workbookStylesheet from "@docs/styles/showcase-workbook.css?url";

export const stackLinks = [
  artStylesheet,
  targetsStylesheet,
  layoutStylesheet,
  workbookStylesheet,
  stylesheet,
].map((href) => ({ rel: "stylesheet", href }));

/**
 * A page under "Does it fit our stack?": the file on the left, the app that it
 * makes beside it, and the steps. Server only, except for the steps' island,
 * which starts the app.
 */
export function StackPage(props: {
  readonly app: StackAppId;
  /** The framework's name. */
  readonly name: string;
  readonly Code: Component;
}) {
  const { file, packages, task } = STACK_APPS[props.app];
  const Code = props.Code;
  return (
    <ShowcasePage
      id={props.app}
      stage={
        <div class="sw-showcase__stage">
          <section aria-label={`${file} and the app it makes`} class="sw-showcase__demo">
            <div class="sw-showcase__app sw-stack" data-app={props.app}>
              {/* The code scrolls, so keyboard users need a stop to scroll it. */}
              {/* oxlint-disable jsx-a11y/no-noninteractive-tabindex */}
              <div
                aria-label={file}
                class="sw-stack__code"
                id="stack-code"
                role="region"
                tabindex="0"
              >
                <Code />
              </div>
              {/* oxlint-enable jsx-a11y/no-noninteractive-tabindex */}
              <div class="sw-stack__app" id="stack-app" />
            </div>
            <Island component={StackSteps} name="stack-steps" props={{ app: props.app }} />
          </section>
        </div>
      }
      task={task}
    >
      <ShowcaseSection
        figure={<CellPicture name="frameworks" />}
        id="stack-start"
        layout="half"
        title={`Put it in your ${props.name} app`}
      >
        <PackageCommand packages={packages} />
        <p>
          <a class="sw-link-arrow" href={`/docs/frameworks/${props.app}/`}>
            Read the {props.name} guide
            <Icon name="arrow-right" />
          </a>
        </p>
      </ShowcaseSection>
    </ShowcasePage>
  );
}
