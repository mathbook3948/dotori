const { getDefaultConfig } = require("expo/metro-config");
const { join } = require("node:path");

const LINK = join(__dirname, "src", "link", "index.ts");
const SAMPLED = join(__dirname, "src", "link", "sampled.ts");

const config = getDefaultConfig(__dirname);

if (process.env.DOTORI_SAMPLED === "1") {
  config.resolver.resolveRequest = (context, name, platform) => {
    const found = context.resolveRequest(context, name, platform);
    return found.type === "sourceFile" && found.filePath === LINK
      ? { ...found, filePath: SAMPLED }
      : found;
  };
}

module.exports = config;
