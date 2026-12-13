import { resolve } from "node:path";

// The charts add-on page is a build of its own, so the main build's size
// evidence stays core's first paint.
export default {
  mode: "production",
  entry: "./src/charts.js",
  output: {
    path: resolve("dist-charts"),
    filename: "charts.js",
    chunkFilename: "[name]-[contenthash].js",
    assetModuleFilename: "assets/[name]-[contenthash][ext]",
    clean: true,
  },
};
