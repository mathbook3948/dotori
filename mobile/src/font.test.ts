import { expect, test } from "bun:test";
import { FONT } from "./font";

const app = new URL("../app.json", import.meta.url);
const desktop = new URL(
  "../../crates/app/src/window/parts.rs",
  import.meta.url,
);

test("the app bundles the windows' font under the name the styles ask for", async () => {
  const config = await Bun.file(app).text();
  const parts = await Bun.file(desktop).text();
  expect(parts).toContain(`FONT: &str = "${FONT}"`);
  expect(config).toContain(`"fontFamily": "${FONT}"`);
  expect(config).toContain("crates/app/fonts/KakaoSmallSans-Regular.ttf");
  expect(config).toContain("crates/app/fonts/KakaoSmallSans-Bold.ttf");
});
// probe
