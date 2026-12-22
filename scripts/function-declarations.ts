/** Reads the engine's function table, one row per worksheet function, from its Rust source. */
import { readFile } from "node:fs/promises";
import { join } from "node:path";

const FUNCTION_TABLE_PATH = "crates/engine/src/calc/functions/table.rs";

export interface FunctionDeclaration {
  readonly name: string;
  readonly spelling: string;
  readonly required: readonly string[];
  readonly optional: readonly string[];
  readonly repeated: {
    readonly kind: "Never" | "InPart" | "Complete";
    readonly list: readonly string[];
  };

  /** Whether every calculation runs the call again. */
  readonly volatile: boolean;
  /** The engine family that loads with the function's first call, as in `families.json`. */
  readonly family: string | undefined;
}

const GROUP = /^ {8}(?:\w+ in Module::(\w+)|None|Some\(Module::\w+\)) => \{$/u;
const ROW_START = /^ {12}[A-Z]\w* = "/u;
const ROW =
  /^\w+ = "([^"]+)", (\w+), \[([^\]]*)\], \[([^\]]*)\], (Never|InPart|Complete)(?: \[([^\]]+)\])?, (.+);$/u;

function words(list: string | undefined): string[] {
  return (list ?? "").split(",").flatMap((word) => word.trim() || []);
}

/** Throws at a row it can't read, so no function is left out unnoticed. */
function parse_function_declarations(source: string): FunctionDeclaration[] {
  const table = source.split(/^functions! \{$/mu)[1];
  if (table === undefined) throw new Error("the function table has no rows");
  const declarations: FunctionDeclaration[] = [];
  let family: string | undefined;
  let row = "";
  for (const line of table.split("\n")) {
    const group = GROUP.exec(line);
    if (group !== null) {
      family = group[1]?.toLowerCase();
      continue;
    }

    if (row === "" && !ROW_START.test(line)) continue;
    row = `${row} ${line.trim()}`.trim();
    if (!row.endsWith(";")) continue;
    const [, name, spelling, required, optional, kind, list, behaviour] = ROW.exec(row) ?? [];
    if (name === undefined || spelling === undefined || behaviour === undefined) {
      throw new Error(`unreadable function row: ${row}`);
    }

    declarations.push({
      name,
      spelling,
      required: words(required),
      optional: words(optional),
      repeated: {
        kind: kind === "InPart" || kind === "Complete" ? kind : "Never",
        list: words(list),
      },
      volatile: behaviour === "VOLATILE" || behaviour.includes("Again::EveryTime"),
      family,
    });

    row = "";
  }

  if (row !== "") throw new Error(`unreadable function row: ${row}`);
  return declarations;
}

/** The functions a formula calls by name; operators such as `A1#` are left out. */
export async function readFunctionDeclarations(root: string): Promise<FunctionDeclaration[]> {
  const source = await readFile(join(root, FUNCTION_TABLE_PATH), "utf8");
  return parse_function_declarations(source).filter(({ spelling }) => spelling !== "Operator");
}
