// Every picture with the cell, by the name that a card or a page uses. Read at build time:
// the browser gets the still, and loads a scene only when its picture comes into view.
import calculation_order from "./scenes/calculation-order.js";
import collaboration from "./scenes/collaboration.js";
import formatting from "./scenes/formatting.js";
import frameworks from "./scenes/frameworks.js";
import getting_started from "./scenes/getting-started.js";
import scrolling from "./scenes/scrolling.js";
import spill from "./scenes/spill.js";
import tutorials from "./scenes/tutorials.js";
import type { Scene } from "./stage.js";

export interface CellPicture {
  readonly scene: Scene;
  /** What happens in it, for people who can't see it. */
  readonly alt: string;
  /** What it explains, under the picture on a page. */
  readonly caption?: string;
}

export const CELL_PICTURES: Readonly<Record<string, CellPicture>> = {
  "getting-started": {
    scene: getting_started,
    alt: "A small square hand draws a green cell in the desert. The cell opens its eyes and waves.",
  },
  frameworks: {
    scene: frameworks,
    alt: "The green cell jumps from house to house. The four houses have the colors of React, Vue, Svelte and TypeScript, and it fits into each.",
  },
  tutorials: {
    scene: tutorials,
    alt: "The green cell pulls one step after another out of the ground, climbs them and plants its flag at the top.",
  },
  formatting: {
    scene: formatting,
    alt: "On a stage, bold makes the green cell fat, italic makes it lean, underline carries it, and it ducks under strikethrough.",
  },
  "calculation-order": {
    scene: calculation_order,
    alt: "Four sleeping cells on shelves, tied by strings. A new number wakes A1, then B1, then C1. D1 sleeps on.",
    caption:
      "A1 changes. B1 reads it and calculates next. C1 reads both, so it waits for B1. D1 reads neither, so nobody wakes it.",
  },
  collaboration: {
    scene: collaboration,
    alt: "Two cells on two islands send each other numbers on paper planes past a lighthouse. In a storm three planes wait on the beach. Afterwards they fly in order, and both islands show the same number.",
    caption:
      "Each edit goes past the server. While the connection is gone, edits wait; afterwards they are sent in the order they were made.",
  },
  scrolling: {
    scene: scrolling,
    alt: "A tower with 1,048,576 floors. Only the three floors in the window have cells in them; the others are empty outlines. The green cell rides the scroll bar.",
    caption:
      "Only the rows in view exist on the screen, whether the sheet has three rows or a million.",
  },
  spill: {
    scene: spill,
    alt: "On the sea floor a cell with =SEQUENCE(1,4) blows three more cells beside it. Then a crab sits in the way, and the cell turns red and shows #SPILL!",
    caption:
      "The result spills into the empty cells beside the formula. With something in the way, the formula shows #SPILL! and writes nothing.",
  },
};
