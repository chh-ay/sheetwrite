/** @jsxImportSource react */
import { chartsAddon } from "@sheetwrite/charts";
import type { Theme } from "@sheetwrite/core";
import { createSpreadsheetShell, type SpreadsheetShell } from "@sheetwrite/core/shell";
import { type RefObject, useEffect, useRef, useState } from "react";

import { type Layout, sheetTheme } from "./layout.js";
import { colours, fitLeague } from "./look.js";
import type { Score } from "./season.js";
import { contents, LEAGUE, readScores, workbook } from "./sheets.js";

import "@sheetwrite/core/shell.css";

interface LeagueProps {
  theme?: Partial<Theme>;
  /** Where the table, the scores and the chart stand on this screen. */
  layout: Layout;
  /** Today's scores, kept while a turned phone gets another layout. */
  scores: RefObject<readonly Score[]>;
}

export function League({ theme, layout, scores }: LeagueProps) {
  const host = useRef<HTMLElement>(null);
  const [shell, setShell] = useState<SpreadsheetShell>();
  const firstTheme = useRef(theme);

  // The shell brings the ribbon, the formula bar, the sheet tabs and the status bar.
  useEffect(() => {
    if (!host.current) return;
    const start = new AbortController();
    let running: SpreadsheetShell | undefined;
    void createSpreadsheetShell(host.current, {
      ribbon: layout.ribbon,
      grid: {
        workbook: workbook(layout),
        theme: sheetTheme(layout, firstTheme.current),
        config: { freezeBars: false },
        engine: { addons: [chartsAddon()] },
        signal: start.signal,
      },
    }).then(
      (started) => {
        running = started;
        const { grid } = started;
        grid.store.applyTransaction({ patches: contents(layout, scores.current) });
        const { row, col } = layout.scores;
        grid.setSelection({ kind: "cell", addr: { sheet: LEAGUE, row: row + 1, col: col + 1 } });
        setShell(started);
      },
      (reason: unknown) => {
        if (!start.signal.aborted) throw reason;
      },
    );
    return () => {
      start.abort();
      if (running) scores.current = readScores(running.grid, layout);
      running?.destroy();
    };
  }, [layout, scores]);

  // The sheet and its chart follow the window's size and the site's colours.
  useEffect(() => {
    const scroller = shell?.element.querySelector(".sheetwrite-scroller");
    if (!shell || !scroller) return;
    shell.setTheme(sheetTheme(layout, theme));
    shell.grid.store.applyTransaction({ patches: colours(layout) });
    const observer = new ResizeObserver(() => fitLeague(shell.grid, layout, scroller));
    observer.observe(scroller);
    return () => observer.disconnect();
  }, [shell, layout, theme]);

  return <main ref={host} />;
}
