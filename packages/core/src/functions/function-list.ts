import { storeEngine } from "../store/engine-registry.js";
import type { Store } from "../types/store.js";
import type {
  BuiltInFunctionMetadata,
  BuiltInFunctionTable,
  FormulaFunctionMetadata,
} from "./types.js";

// Formula help reads this list in every grid; the host function registry, which
// only `@sheetwrite/core/functions` needs, stays out of this module's imports.

/** Row flag bits; `scripts/formula-docs.ts` writes the same bits. */
const FUNCTION_FLAG_VOLATILE = 1;
const FUNCTION_FLAG_ANY_ARGUMENT_COUNT = 2;

/**
 * The engine's built-in functions. A static import would put the table in
 * every bundle that includes the store, so it loads on the first call and
 * bundlers split it into its own chunk, with the values Excel's Formula
 * AutoComplete lists for some arguments.
 */
async function built_in_functions(): Promise<BuiltInFunctionMetadata[]> {
  const { BUILT_IN_FUNCTIONS, ARGUMENT_CHOICES } =
    await import("../generated/function-metadata.js");
  // The decoder reads the declared row layout, not whatever the generated module infers.
  const table: BuiltInFunctionTable = BUILT_IN_FUNCTIONS;

  return table.functions.flatMap(([name, family, profile, flags, names, summary, texts]) => {
    const family_title = table.families[family];
    const signature = table.profiles[profile];
    const argument_names = table.argumentNames[names];
    if (family_title === undefined || signature === undefined || argument_names === undefined) {
      return [];
    }

    const choices = ARGUMENT_CHOICES[name];
    return [
      {
        name,
        description: summary,
        category: family_title,
        arguments: signature.arguments.map((argument, index) => {
          const argument_choices = choices?.[index];
          const [text = -1, pair_text = -1] = texts[index] ?? [];
          const pair_description = table.argumentTexts[pair_text];

          return {
            ...argument,
            name: argument_names[index] ?? "",
            description: table.argumentTexts[text] ?? "",
            ...(pair_description === undefined ? {} : { pairDescription: pair_description }),
            ...(argument_choices === undefined ? {} : { choices: argument_choices }),
          };
        }),
        returnKind: signature.returnKind,
        examples: [],
        volatile: (flags & FUNCTION_FLAG_VOLATILE) !== 0,
        ...((flags & FUNCTION_FLAG_ANY_ARGUMENT_COUNT) === 0 ? {} : { anyArgumentCount: true }),
      },
    ];
  });
}

/**
 * The engine's built-in functions, then the host functions of `store` in
 * registration order. A store without an engine has only the built-in
 * functions.
 */
export async function storeFunctions(store: Store): Promise<FormulaFunctionMetadata[]> {
  const host_functions = storeEngine(store)?.hostFunctions?.metadata() ?? [];

  return [...(await built_in_functions()), ...host_functions];
}
