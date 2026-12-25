import { createGrid } from "@sheetwrite/core";

import "@sheetwrite/core/shell.css";
import "@sheetwrite/core/styles.css";

const host = document.createElement("div");
document.body.append(host);
await createGrid(host, { data: {} as never, workbook: {} as never });
