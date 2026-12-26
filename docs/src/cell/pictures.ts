import adding from "./scenes/adding.js";
import airport from "./scenes/airport.js";
import bottles from "./scenes/bottles.js";
import bridge from "./scenes/bridge.js";
import building from "./scenes/building.js";
// Every picture with the cell, by the name that a card or a page uses. Read at build time:
// the browser gets the still, and loads a scene only when its picture comes into view.
import calculation_order from "./scenes/calculation-order.js";
import collaboration from "./scenes/collaboration.js";
import dominoes from "./scenes/dominoes.js";
import dressing from "./scenes/dressing.js";
import errors from "./scenes/errors.js";
import fill from "./scenes/fill.js";
import filter from "./scenes/filter.js";
import finger from "./scenes/finger.js";
import fishing from "./scenes/fishing.js";
import formatting from "./scenes/formatting.js";
import frameworks from "./scenes/frameworks.js";
import gate from "./scenes/gate.js";
import getting_started from "./scenes/getting-started.js";
import groups from "./scenes/groups.js";
import hats from "./scenes/hats.js";
import intersection from "./scenes/intersection.js";
import iteration from "./scenes/iteration.js";
import keys from "./scenes/keys.js";
import kitchen from "./scenes/kitchen.js";
import lantern from "./scenes/lantern.js";
import library from "./scenes/library.js";
import machine from "./scenes/machine.js";
import mirrors from "./scenes/mirrors.js";
import muzzle from "./scenes/muzzle.js";
import offset from "./scenes/offset.js";
import photos from "./scenes/photos.js";
import radio from "./scenes/radio.js";
import references from "./scenes/references.js";
import scrolling from "./scenes/scrolling.js";
import selection from "./scenes/selection.js";
import sorting from "./scenes/sorting.js";
import spill from "./scenes/spill.js";
import sprint from "./scenes/sprint.js";
import station from "./scenes/station.js";
import tutorials from "./scenes/tutorials.js";
import two_floors from "./scenes/two-floors.js";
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
  errors: {
    scene: errors,
    alt: "Three cells with their formulas. A1 sneezes #DIV/0!, B1 catches it and turns red as well. C1 wears a mask: the germs bounce off, and it shows 0.",
    caption:
      "A1 divides by zero. B1 reads A1, so it shows the same error. IFERROR in C1 catches it and gives 0 instead.",
  },
  fill: {
    scene: fill,
    alt: "The hand of a cell pulls a folded chain of paper dolls apart. They wake up as 30, 40 and 50, beside 10 and 20.",
    caption: "The first two cells say how the series goes, and the fill handle writes the rest.",
  },
  references: {
    scene: references,
    alt: "Copies of two formulas as boats. Copies of =A1*2 are tied to the buoys A1, A2 and A3. Copies of =$D$1*2 are all tied to the anchored buoy D1.",
    caption: "Filled down, A1 becomes A2 and A3. $D$1 stays where it is.",
  },
  offset: {
    scene: offset,
    alt: "On a treasure map the cell starts at A1, hops two rows down and three columns to the right, digs, and finds a chest with 42.",
    caption:
      "OFFSET starts at A1, goes 2 rows down and 3 columns to the right, and reads the cell there.",
  },
  intersection: {
    scene: intersection,
    alt: "Fifteen cells sleep in the dark. One lamp lights row 2, another lights column D. Where the beams cross, a cell wakes up and waves.",
    caption: "A space between two ranges asks for the cells they share. Here that is D2.",
  },
  iteration: {
    scene: iteration,
    alt: "A cell runs in a wheel, and a printer writes the result of each round: 0, 4, 6, 7, 7.5, 7.75 and finally 8. Then the wheel stops.",
    caption:
      "The formula in A1 reads A1. Each pass uses the last result, until the value hardly changes.",
  },
  selection: {
    scene: selection,
    alt: "The green cell dances on a floor of tiles. The floor lights up as one cell, a range, two ranges, a column and a row.",
    caption:
      "One cell, a range, several ranges, a column, a row: the selection is always a list of ranges.",
  },
  filter: {
    scene: filter,
    alt: "A small sheet hangs on the wall like a blind. A doorman with the sign > 5 asks each row. Rows 2 and 4, with 3 and 1, fold flat, and rows 3 and 5 move together. Later they unfold again.",
    caption:
      "The rows that don't match are hidden, not deleted. The others keep their row numbers, 3 and 5.",
  },
  sorting: {
    scene: sorting,
    alt: "Four cells stand by height for a photo. Afterwards each goes back to its own place on the floor.",
    caption: "A view sort changes the order you see. Each row keeps its place in the data.",
  },
  groups: {
    scene: groups,
    alt: "Cells of three colors fall on three heaps, East, North and South. The heaps become columns, and each shows its sum.",
    caption: "The rows of each region come together, and each group gives one sum.",
  },
  dominoes: {
    scene: dominoes,
    alt: "The cell pushes the first of seven dominoes. They fall one after another, and the last cell jumps from 28 to 35.",
  },
  hats: {
    scene: hats,
    alt: "Hats fall on the green cell: a chart, a filter, a painter's beret with a brush, a lock. It throws each away for the next.",
  },
  station: {
    scene: station,
    alt: "A formula that adds B900 to B902 shows #GETTING_DATA. A train brings the three rows, and the cell turns green and shows 1,250.",
    caption:
      "The rows are not loaded yet, so the formula shows #GETTING_DATA. When their page arrives, it calculates by itself.",
  },
  lantern: {
    scene: lantern,
    alt: "The cell walks along a street of houses with a lantern. The houses around it are lit and lived in; those far behind go dark again.",
    caption:
      "Each house is a page of rows. The pages around the view are loaded, and pages far away are given up again.",
  },
  fishing: {
    scene: fishing,
    alt: "The cell on a jetty throws its line far out, past everything in between, and pulls in the rows 9001 to 9003. Then it shows 100.",
    caption:
      "The formula is in view, but the rows it reads are not. Only those rows are loaded for it.",
  },
  bridge: {
    scene: bridge,
    alt: "A small runner carries 140 from the house of the object over a rope bridge to the house of the row, and later carries 95 back.",
    caption:
      "A change in your object reaches its row, and an edit in the grid reaches your object.",
  },
  dressing: {
    scene: dressing,
    alt: "Rule 1 puts a red hat on the cell. Rule 2 offers a blue hat, which bounces off, and a scarf, which stays.",
    caption:
      "Where two rules set the same thing, the first one wins. The second adds only what the first left free.",
  },
  mirrors: {
    scene: mirrors,
    alt: "A cell with 0.5 walks along four mirrors. They show it as 50%, $0.50, 1/2 and 12:00.",
    caption: "The value stays 0.5. The format decides only what the cell shows.",
  },
  adding: {
    scene: adding,
    alt: "Three copied cells, 5, 10 and an empty one, jump onto three cells with 20. The first two become 25 and 30; the empty one bounces off, and 20 stays.",
    caption: "Paste Special with Add puts the copied numbers on top. An empty cell adds nothing.",
  },
  finger: {
    scene: finger,
    alt: "A huge finger taps the cell, double-taps it, drags the sheet and pulls the handle of the selection.",
    caption: "What a finger does depends on where it goes down and whether it moves.",
  },
  muzzle: {
    scene: muzzle,
    alt: "A cell with the text =1+1 has horns and teeth. A guard gives it an apostrophe, it turns harmless and walks into the CSV file. Hello walks in as it is.",
    caption:
      "With the option on, a text that looks like a formula gets an apostrophe in the file, so no other program runs it.",
  },
  building: {
    scene: building,
    alt: "A crane sets the tabs, the grid, the formula bar and the ribbon of an app on top of each other. Then the cell moves in.",
    caption: "One call puts the parts together around one grid.",
  },
  gate: {
    scene: gate,
    alt: "Your edit gets two stamps on its way into the workbook, undo and send. A change from the others walks in without a stamp.",
    caption:
      "Every change goes through the same gate. Only your own can be undone here, and only your own are sent.",
  },
  bottles: {
    scene: bottles,
    alt: "The cell puts a copy of its message on a shelf and throws it to sea in a bottle. A shark takes the first bottle, so the same message goes again. When the answer comes, the copy goes too.",
    caption:
      "A commit is saved before it is sent. If no answer comes, it is sent again with the same number, and it is removed only when the server has confirmed it.",
  },
  photos: {
    scene: photos,
    alt: "The cell takes a photo of a plant at each stage and hangs it on a line. It pulls at the first photo, and the plant is small again.",
    caption:
      "Each version can be looked at and brought back. The later versions stay in the archive.",
  },
  keys: {
    scene: keys,
    alt: "Orders with colored keys walk to the houses North and South. Each key opens one house, whose number grows. The last order's key fits nowhere.",
    caption:
      "Many orders can have the key of the same region. The number on each house is the sum of its orders.",
  },
  kitchen: {
    scene: kitchen,
    alt: "A guest, your app, orders. The cell carries the order to the kitchen, where the engine cooks, and brings a plate back to the table.",
    caption:
      "Your app asks the grid. The engine keeps the cells and calculates them, and the grid brings back only the rows in view.",
  },
  airport: {
    scene: airport,
    alt: "Files ride through a scanner as suitcases. XLSX and CSV become sheets. A suitcase with a bomb is stopped and sent back.",
    caption:
      "Each file is checked before anything is kept. What passes becomes a workbook, and a file over the limits is refused.",
  },
  library: {
    scene: library,
    alt: "The cell rolls along full bookshelves on a ladder and pulls out one book after another.",
  },
  machine: {
    scene: machine,
    alt: "Values jump into a machine with the name of a function, and the cell gets the result: SUM makes 12 of 3, 4 and 5, MAX keeps the 8 and throws the others out, UPPER turns hi into HI.",
  },
  sprint: {
    scene: sprint,
    alt: "The cell runs so fast through a desert that its hand flies behind it.",
  },
  "two-floors": {
    scene: two_floors,
    alt: "Upstairs, on the main thread, the cell waves to a visitor. Downstairs a worker paints a picture, which then hangs upstairs.",
    caption: "The worker paints while the main thread keeps answering the reader.",
  },
  radio: {
    scene: radio,
    alt: "The cell hops over three cells of a sheet, and its twin in a radio reads each one aloud: A2, North. B2, 128. C2, $42.",
    caption:
      "The canvas is only a picture. A hidden table beside it says the same to a screen reader.",
  },
};
