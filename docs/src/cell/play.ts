// Brings the pictures on a page to life while they are in view.
import { liveIn, type Pointer, type Scene } from "./stage.js";

const SCENES = import.meta.glob<{ default: Scene }>("./scenes/*.ts");

/** How long the cell goes on looking at a pointer that rests, in milliseconds. */
const ATTENTION = 2500;

class Player {
  private draw: ReturnType<Scene["build"]> | undefined;
  private scene: Scene | undefined;
  /** The scene's own clock, which stands still while nobody sees it. */
  private time = 0;

  constructor(private readonly svg: SVGSVGElement) {}

  async load(): Promise<void> {
    const found = await SCENES[`./scenes/${this.svg.dataset.cellScene}.ts`]?.();
    if (found === undefined) return;
    this.scene = found.default;
    this.time = this.scene.still;
    this.draw = liveIn(this.svg, this.scene);
  }

  step(seconds: number, pointer: { x: number; y: number } | null): void {
    if (this.draw === undefined || this.scene === undefined) return;
    this.time += seconds;
    this.draw(this.time, pointer === null ? null : this.inside(pointer));
  }

  rest(): void {
    if (this.scene === undefined) return;
    this.time = this.scene.still;
    this.draw?.(this.time, null);
  }

  private inside(pointer: { x: number; y: number }): Pointer {
    const box = this.svg.getBoundingClientRect();
    const view = this.svg.viewBox.baseVal;
    const scale = view.width / Math.max(1, box.width);
    return { x: view.x + (pointer.x - box.left) * scale, y: (pointer.y - box.top) * scale };
  }
}

export function playPictures(pictures: readonly SVGSVGElement[]): void {
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  const players = new Map<Element, Player>();
  const seen = new Set<Player>();
  let pointer = { x: 0, y: 0, at: Number.NEGATIVE_INFINITY };
  let last = 0;
  let is_running = false;

  const frame = (now: number): void => {
    if (seen.size === 0 || calm.matches) {
      is_running = false;
      return;
    }
    const seconds = Math.min(0.1, (now - last) / 1000);
    last = now;
    const watched = now - pointer.at < ATTENTION ? pointer : null;
    for (const player of seen) player.step(seconds, watched);
    requestAnimationFrame(frame);
  };
  const run = (): void => {
    if (is_running || calm.matches) return;
    is_running = true;
    last = performance.now();
    requestAnimationFrame(frame);
  };

  const observer = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting: is_seen } of entries) {
      let player = players.get(target);
      if (!is_seen) {
        if (player !== undefined) seen.delete(player);
        continue;
      }
      if (calm.matches) continue;
      if (player === undefined) {
        player = new Player(target as SVGSVGElement);
        players.set(target, player);
        void player.load();
      }
      seen.add(player);
    }
    run();
  });
  for (const picture of pictures) observer.observe(picture);

  window.addEventListener(
    "pointermove",
    ({ clientX: x, clientY: y }) => {
      pointer = { x, y, at: performance.now() };
    },
    { passive: true },
  );
  calm.addEventListener("change", () => {
    for (const player of players.values()) player.rest();
    // Observing anew reports which pictures are in view now.
    for (const picture of pictures) {
      observer.unobserve(picture);
      observer.observe(picture);
    }
  });
}
