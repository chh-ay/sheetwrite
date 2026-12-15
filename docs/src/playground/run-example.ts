import { formatValue } from "./console-format.js";
import { type ExampleError, exampleError, SOURCE_NAME } from "./example-error.js";
import { type PlaygroundRuntime, RUNTIME_KEY } from "./runtime-contract.js";
// A worker bundle is built on its own, so the engine and packages the frame
// loads never join the page's chunks.
import runtimeUrl from "./runtime.ts?worker&url";

/**
 * Runs a runnable example in its frame. The page compiles the example's
 * TypeScript to plain JavaScript, the frame loads the packages the example
 * imports (see runtime.ts), and the example then runs in the frame, with the
 * frame's `document`, so `#grid` is the frame's grid host. The example's
 * console output and errors come back to the page through the callbacks.
 */

/** One console call of the example, as text. */
export interface ConsoleEntry {
  readonly level: ConsoleLevel;
  readonly text: string;
}

/** Where a run reports to. */
export interface ExampleReporter {
  console(entry: ConsoleEntry): void;
  error(error: ExampleError): void;
}

type ConsoleLevel = "log" | "info" | "warn" | "error" | "debug";
const CONSOLE_LEVELS: readonly ConsoleLevel[] = ["log", "info", "warn", "error", "debug"];

/** Compiles TypeScript to JavaScript; imports become `require` calls the frame answers. */
async function compile(code: string): Promise<string> {
  const { transform } = await import("sucrase");
  return transform(code, {
    transforms: ["typescript", "imports"],
    filePath: SOURCE_NAME,
    disableESTransforms: true,
  }).code;
}

/** The package specifiers compiled code requires, in order, once each. */
function required_specifiers(compiled: string): string[] {
  const specifiers = [...compiled.matchAll(/\brequire\((['"])([^'"]+)\1\)/g)].map(
    (match) => match[2] ?? "",
  );
  return [...new Set(specifiers)];
}

/** A compile error: Sucrase ends its message with the position, as `(line:column)`. */
function compile_error(reason: unknown): ExampleError {
  const message = reason instanceof Error ? reason.message : String(reason);
  const position = /\s*\((\d+):\d+\)\s*$/.exec(message);
  return {
    name: "SyntaxError",
    message: message.slice(0, position?.index).replace(/^Error transforming [^:]+:\s*/, ""),
    line: position?.[1] === undefined ? undefined : Number.parseInt(position[1], 10),
  };
}

/** The frame's page: the site's stylesheets, its theme, and the `#grid` host examples use. */
export function frameDocument(): string {
  const stylesheets = Array.from(
    document.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"]'),
    (link) => `<link rel="stylesheet" href="${link.href}">`,
  ).join("");
  const theme = document.documentElement.dataset.theme ?? "light";
  return `<!doctype html><html lang="en" data-theme="${theme}"><head><meta charset="utf-8">${stylesheets}<style>html,body{margin:0;background:transparent;color-scheme:${theme}}</style></head><body><div id="grid"></div></body></html>`;
}

/**
 * A global of the frame's realm. The frame's `Function`, `console` and
 * observers belong to the frame, so code made with them runs there.
 */
function frame_global<Value>(view: Window, name: PropertyKey): Value {
  return Reflect.get(view, name) as Value;
}

/** The runtime in the frame's realm, imported by the frame's own `import()`. */
async function frame_runtime(view: Window): Promise<PlaygroundRuntime> {
  const FrameFunction = frame_global<FunctionConstructor>(view, "Function");
  const import_in_frame = new FrameFunction("url", "return import(url)") as (
    url: string,
  ) => Promise<unknown>;
  await import_in_frame(new URL(runtimeUrl, location.href).href);
  const runtime = frame_global<PlaygroundRuntime | undefined>(view, RUNTIME_KEY);
  if (runtime === undefined) throw new Error("The playground runtime did not start in the frame");
  return runtime;
}

/** Reports the frame's console calls and uncaught errors to the page. */
function watch_frame(view: Window, report: ExampleReporter): void {
  const frame_console = frame_global<Console>(view, "console");
  for (const level of CONSOLE_LEVELS) {
    const original = frame_console[level].bind(frame_console);
    frame_console[level] = (...values: unknown[]) => {
      original(...values);
      report.console({ level, text: values.map((value) => formatValue(value)).join(" ") });
    };
  }
  view.addEventListener("error", (event) =>
    report.error(exampleError(event.error ?? event.message)),
  );
  view.addEventListener("unhandledrejection", (event) => report.error(exampleError(event.reason)));
}

/**
 * Runs `code` in `frame`, which shows {@link frameDocument}. Resolves `true`
 * when the example finished, or `false` after it reported an error.
 */
export async function runExample(
  frame: HTMLIFrameElement,
  code: string,
  report: ExampleReporter,
): Promise<boolean> {
  const view = frame.contentWindow;
  if (view === null) throw new Error("The example frame has no window");
  watch_frame(view, report);

  let compiled: string;
  try {
    compiled = await compile(code);
  } catch (error) {
    report.error(compile_error(error));
    return false;
  }

  try {
    const runtime = await frame_runtime(view);
    const packages = await runtime.loadPackages(required_specifiers(compiled));
    const require = (specifier: string) => packages.get(specifier);
    const FrameFunction = frame_global<FunctionConstructor>(view, "Function");
    const example = new FrameFunction(
      "require",
      "exports",
      "module",
      `return (async () => {\n${compiled}\n})();\n//# sourceURL=${SOURCE_NAME}`,
    ) as (...args: unknown[]) => Promise<void>;
    const exports = {};
    await example(require, exports, { exports });
    return true;
  } catch (error) {
    report.error(exampleError(error));
    return false;
  }
}

/**
 * Calls `observe` when the frame's body changes size, with the frame's own
 * observer, in the next animation frame. `observe` resizes the frame, and the
 * body is at least as tall as the frame (the site's `min-height: 100vh`), so
 * resizing the frame inside the observer's callback resizes the body again in
 * the same frame. The browser reports that resize loop as an error in the
 * frame, and the example then shows the error.
 */
export function watchFrameHeight(
  frame: HTMLIFrameElement,
  observe: (height: number) => void,
): void {
  const view = frame.contentWindow;
  if (view === null) return;
  const body = view.document.body;
  const FrameResizeObserver = frame_global<typeof ResizeObserver>(view, "ResizeObserver");
  let pending = 0;
  new FrameResizeObserver(() => {
    view.cancelAnimationFrame(pending);
    pending = view.requestAnimationFrame(() => observe(body.scrollHeight));
  }).observe(body);
}

export async function followSiteTheme(frame: HTMLIFrameElement): Promise<void> {
  const view = frame.contentWindow;
  if (view === null) return;
  const theme = document.documentElement.dataset.theme ?? "light";
  view.document.documentElement.dataset.theme = theme;
  view.document.documentElement.style.colorScheme = theme;
  (await frame_runtime(view)).applySiteTheme();
}
