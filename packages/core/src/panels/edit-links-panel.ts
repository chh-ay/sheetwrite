import { externalLinkResolverOf } from "../external-link-session.js";
import {
  breakExternalLinks,
  changeExternalLinkSource,
  type ExternalLinkUpdate,
  listExternalLinks,
  updateExternalLinks,
} from "../external-links.js";
import type { ExternalLink } from "../types/external-link.js";
import type { Grid, GridPanel } from "../types/grid.js";
import {
  panelActions,
  panelButton,
  panelCard,
  panelField,
  panelList,
  panelMeta,
  panelNote,
  panelStatus,
  panelTextInput,
  rebuildPanel,
} from "./panel-dom.js";

const STATUS_TEXT: Readonly<Record<ExternalLinkUpdate["status"], string>> = {
  updated: "Updated",
  unavailable: "Source not available; saved values kept",
  failed: "Update failed; saved values kept",
};

/**
 * Data › Queries & Connections › Edit Links: the workbook's links to other
 * workbooks, with Update Values (when the host connected a resolver), Change
 * Source and Break Link. Every change is one undoable document transaction.
 */
export function editLinksPanel(grid: Grid): GridPanel {
  return {
    title: "Edit Links",
    render(body) {
      /** The last update result of each link, by lowercase book name. */
      const statuses = new Map<string, string>();
      /** The link whose Change Source form or Break Link confirmation is open. */
      let editing: { book: string; mode: "source" | "break" } | null = null;
      let message: string | null = null;
      let busy = false;

      const update = async (books: readonly string[]): Promise<void> => {
        const resolve = externalLinkResolverOf(grid);
        if (resolve === undefined || busy) return;
        busy = true;
        message = "Updating values…";
        draw();
        const updates = await updateExternalLinks(grid, resolve, books);
        for (const result of updates)
          statuses.set(result.book.toLowerCase(), STATUS_TEXT[result.status]);
        busy = false;
        message = null;
        draw();
      };

      const link_card = (link: ExternalLink, can_update: boolean): HTMLElement => {
        const key = link.book.toLowerCase();
        const card = panelCard(link.book);
        card.append(
          panelMeta(`Location: ${link.target}`),
          panelMeta(`Status: ${statuses.get(key) ?? "Saved values"}`),
        );

        if (editing?.book === link.book && editing.mode === "source") {
          const form = document.createElement("form");
          form.className = "sheetwrite-panel-form";
          const book = panelField("File name", panelTextInput(link.book), `source-book-${key}`);
          const target = panelField(
            "Location",
            panelTextInput(link.target),
            `source-target-${key}`,
          );
          const save = document.createElement("button");
          save.type = "submit";
          save.className = "sheetwrite-panel-control";
          save.dataset.variant = "primary";
          save.textContent = "Change Source";
          save.dataset.focusKey = `source-save-${key}`;
          form.append(
            book.element,
            target.element,
            panelActions(
              save,
              panelButton(
                "Cancel",
                () => {
                  editing = null;
                  draw();
                },
                `source-cancel-${key}`,
              ),
            ),
          );
          form.addEventListener("submit", (event) => {
            event.preventDefault();
            const next = { book: book.control.value.trim(), target: target.control.value.trim() };
            if (next.book === "" || next.target === "" || /[[\]]/.test(next.book)) {
              book.setError("Enter a file name without brackets and a location.");
              return;
            }
            if (!changeExternalLinkSource(grid, link.book, next)) {
              book.setError("The workbook did not accept the new source.");
              return;
            }
            editing = null;
            draw();
          });
          card.append(form);
          return card;
        }

        if (editing?.book === link.book && editing.mode === "break") {
          const confirm = document.createElement("div");
          confirm.className = "sheetwrite-panel-confirm";
          confirm.setAttribute("role", "alertdialog");
          confirm.setAttribute("aria-label", `Break the link to ${link.book}`);
          confirm.append(
            panelNote(
              "Breaking the link replaces every formula that reads this workbook with its current value.",
            ),
            panelActions(
              panelButton(
                "Break Link",
                () => {
                  editing = null;
                  message = breakExternalLinks(grid, [link.book])
                    ? null
                    : "The workbook did not accept the change.";
                  draw();
                },
                `break-confirm-${key}`,
                true,
              ),
              panelButton(
                "Cancel",
                () => {
                  editing = null;
                  draw();
                },
                `break-cancel-${key}`,
              ),
            ),
          );
          card.append(confirm);
          return card;
        }

        const update_button = panelButton(
          "Update Values",
          () => {
            void update([link.book]);
          },
          `update-${key}`,
        );
        update_button.disabled = !can_update;
        const actions = panelActions(
          update_button,
          panelButton(
            "Change Source",
            () => {
              editing = { book: link.book, mode: "source" };
              draw();
            },
            `source-${key}`,
          ),
          panelButton(
            "Break Link",
            () => {
              editing = { book: link.book, mode: "break" };
              draw();
            },
            `break-${key}`,
          ),
        );
        for (const action of actions.children) {
          action.setAttribute("aria-label", `${action.textContent} for ${link.book}`);
        }
        card.append(actions);
        return card;
      };

      const draw = (): void =>
        rebuildPanel(body, (target) => {
          const links = listExternalLinks(grid);
          if (links.length === 0) {
            target.append(panelNote("This workbook has no links to other workbooks."));
            return;
          }

          const can_update = externalLinkResolverOf(grid) !== undefined && !busy;
          const all = panelButton(
            "Update All",
            () => {
              void update(links.map((link) => link.book));
            },
            "update-all",
          );
          all.disabled = !can_update;
          target.append(panelActions(all));
          if (!can_update && !busy) {
            target.append(panelNote("This app can't open the linked workbooks to update values."));
          }
          if (message !== null) {
            const status = panelStatus();
            status.textContent = message;
            target.append(status);
          }
          const list = panelList("Linked workbooks");
          for (const link of links) list.append(link_card(link, can_update));
          target.append(list);
        });

      draw();
      return grid.on("change", draw);
    },
  };
}
