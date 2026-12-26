import type { Theme } from "@sheetwrite/core";
import { createElement, useEffect, useRef, useState } from "react";

import { mountReact } from "../react/mount-react.js";
import { currentLayout } from "./layout.js";
import { League } from "./League.js";
import type { Score } from "./season.js";
import { knownScores } from "./sheets.js";

/** Another layout is another workbook, so the app starts again with the scores that it had. */
function LeagueForWindow({ theme }: { theme?: Partial<Theme> }) {
  const [layout, setLayout] = useState(currentLayout);
  const scores = useRef<readonly Score[]>(knownScores);
  useEffect(() => {
    const follow = () => setLayout(currentLayout());
    addEventListener("resize", follow);
    return () => removeEventListener("resize", follow);
  }, []);
  return createElement(League, { key: layout.widths.length, theme, layout, scores });
}

export const mount = mountReact(LeagueForWindow);
