/**
 * The landing's behaviour that needs no component (routes/index.tsx renders
 * it as static markup): the sheet's pointer glow and the install command's
 * copy button. The islands client runs it on the landing only.
 */

const RADIUS_CELLS = 1.6;
const FADE_PER_SECOND = 1.5;
const FILL_ALPHA = 0.13;
const LINE_ALPHA = 0.45;
/** How long the copy button shows that it copied. */
const COPIED_MS = 2000;

/** The sheet's cells on screen: where column A starts and one cell's size. */
interface SheetCells {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly columns: number;
}

/**
 * Lights the sheet's cells around the pointer. Cells near the pointer fill
 * in, then fade over about a second, so moving the pointer leaves a short
 * trail across the sheet.
 *
 * The canvas is fixed to the viewport, behind the content, and ignores the
 * pointer, so only empty cells show the light. Cells are the page's own:
 * the columns of the landing's `main` and its rows (styles/landing/base.css);
 * the ruler above the sheet is one row tall.
 * It reacts only to mouse pointers (not touch or pen), only when motion is
 * allowed and only in the dark theme (docs/contributing/design.md keeps glow
 * out of the light one). The loop stops as soon as every cell has faded.
 */
function install_grid_glow(canvas: HTMLCanvasElement): void {
  const sheet = document.querySelector<HTMLElement>(".sw-landing main");
  const ruler = document.querySelector<HTMLElement>(".sw-sheet-ruler");
  const context = canvas.getContext("2d");
  if (sheet === null || ruler === null || context === null) return;
  const allowed = window.matchMedia("(prefers-reduced-motion: no-preference)");

  /** Cell key "column,row" → intensity in [0, 1]. */
  const cells = new Map<string, number>();
  let pointer: { x: number; y: number } | null = null;
  let raf = 0;
  let last = 0;
  let color = "#34d399";

  const sheet_cells = (): SheetCells => {
    const columns =
      Number.parseInt(getComputedStyle(sheet).getPropertyValue("--sheet-columns"), 10) || 1;
    const box = sheet.getBoundingClientRect();
    return {
      left: box.left,
      top: box.top,
      width: box.width / columns,
      height: ruler.getBoundingClientRect().height,
      columns,
    };
  };

  const resize = (): void => {
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.round(window.innerWidth * ratio);
    canvas.height = Math.round(window.innerHeight * ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
  };
  // Read on every wake, so a theme switch changes the colour.
  const read_color = (): void => {
    color = getComputedStyle(sheet).getPropertyValue("--sw-accent").trim() || color;
  };

  const frame = (now: number): void => {
    const seconds = Math.min(0.1, (now - last) / 1000);
    last = now;
    const { left, top, width, height, columns } = sheet_cells();

    // Light cells around the pointer, strongest at its cell.
    if (pointer !== null) {
      const column = Math.floor((pointer.x - left) / width);
      const row = Math.floor((pointer.y - top) / height);
      const reach = Math.ceil(RADIUS_CELLS);
      for (let dy = -reach; dy <= reach; dy++) {
        for (let dx = -reach; dx <= reach; dx++) {
          // The sheet has no cells outside its columns.
          if (column + dx < 0 || column + dx >= columns || row + dy < 0) continue;
          const distance = Math.hypot(dx, dy);
          const strength = 1 - distance / RADIUS_CELLS;
          if (strength <= 0) continue;
          const key = `${column + dx},${row + dy}`;
          cells.set(key, Math.max(cells.get(key) ?? 0, strength));
        }
      }
      // Cells are keyed in sheet coordinates, so the pointer is used once per
      // move; a still pointer lets its cells fade and the loop stop.
      pointer = null;
    }

    context.clearRect(0, 0, window.innerWidth, window.innerHeight);
    context.fillStyle = color;
    context.strokeStyle = color;
    context.lineWidth = 1;
    for (const [key, value] of cells) {
      const next = value - FADE_PER_SECOND * seconds;
      if (next <= 0) {
        cells.delete(key);
        continue;
      }
      cells.set(key, next);
      const [column = 0, row = 0] = key.split(",").map(Number);
      const x = left + column * width;
      const y = top + row * height;
      context.globalAlpha = FILL_ALPHA * next;
      context.fillRect(x + 1, y + 1, width - 1, height - 1);
      context.globalAlpha = LINE_ALPHA * next;
      context.strokeRect(x + 0.5, y + 0.5, width, height);
    }
    context.globalAlpha = 1;
    raf = cells.size > 0 ? requestAnimationFrame(frame) : 0;
  };

  const wake = (): void => {
    if (raf !== 0) return;
    last = performance.now();
    read_color();
    raf = requestAnimationFrame(frame);
  };

  resize();
  window.addEventListener("resize", resize);
  window.addEventListener(
    "pointermove",
    (event) => {
      const is_dark = document.documentElement.dataset.theme === "dark";
      if (!allowed.matches || !is_dark || event.pointerType !== "mouse") return;
      pointer = { x: event.clientX, y: event.clientY };
      wake();
    },
    { passive: true },
  );
  document.documentElement.addEventListener("pointerleave", () => {
    pointer = null;
  });
  // Scrolling moves the sheet under a still pointer: redraw so cells stay aligned.
  window.addEventListener(
    "scroll",
    () => {
      if (cells.size > 0) wake();
    },
    { passive: true },
  );
}

/** A button with `data-copy` copies that text and shows that it did. */
function install_copy_button(button: HTMLButtonElement): void {
  const label = button.getAttribute("aria-label") ?? "";
  let reset = 0;
  button.addEventListener("click", () => {
    void navigator.clipboard.writeText(button.dataset.copy ?? "").then(
      () => {
        button.dataset.state = "copied";
        button.setAttribute("aria-label", "Copied");
        window.clearTimeout(reset);
        reset = window.setTimeout(() => {
          delete button.dataset.state;
          button.setAttribute("aria-label", label);
        }, COPIED_MS);
      },
      () => {
        button.setAttribute("aria-label", "Cannot copy. Allow clipboard access and try again.");
      },
    );
  });
}

export function installLanding(): void {
  const glow = document.querySelector(".sw-landing__glow");
  if (glow instanceof HTMLCanvasElement) install_grid_glow(glow);
  for (const button of document.querySelectorAll<HTMLButtonElement>(".sw-landing [data-copy]")) {
    install_copy_button(button);
  }
}
