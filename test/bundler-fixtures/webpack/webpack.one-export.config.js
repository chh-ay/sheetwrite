import { resolve } from "node:path";

// A bundle that imports one helper, built on its own: it measures what core
// costs an app that uses little.
export default {
  mode: "production",
  entry: "./src/one-export.js",
  output: {
    path: resolve("dist-one-export"),
    filename: "one-export.js",
    clean: true,
  },
};
