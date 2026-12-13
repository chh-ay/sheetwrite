/** @type {import('next').NextConfig} */
const nextConfig = {
  output: "export",
  productionBrowserSourceMaps: true,
  outputFileTracingRoot: import.meta.dirname,
};

export default nextConfig;
