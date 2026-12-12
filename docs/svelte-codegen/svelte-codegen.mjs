// Turns Svelte samples into TypeScript for the hover engine, in a process of its own:
// svelte2tsx parses each sample's scripts through a TypeScript API process, which lives
// only as long as this one. Reads a JSON array of sources on stdin and writes a JSON array
// of `{ code, map }` or `{ error }` to stdout, then exits.
import { createTsgoFacade, svelte2tsx } from "svelte2tsx/tsgo";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const typescript = await createTsgoFacade();
const results = await Promise.all(
  JSON.parse(input).map(async (source) => {
    try {
      const transformed = await svelte2tsx(source, {
        filename: "Component.svelte",
        isTsFile: true,
        mode: "ts",
        typescript,
      });
      return { code: transformed.code, map: transformed.map.toString() };
    } catch (error) {
      // Reported per sample.
      return { error: error instanceof Error ? error.message : String(error) };
    }
  }),
);
typescript.dispose();
process.stdout.write(JSON.stringify(results));
