// Electron smoke for scrolling a normal-length chat, and for the rail's shape.
//
// The unit tests cover the logic; this covers the thing the logic is for —
// a real scroller, real wheel events, real row heights. It drives the built
// renderer in the real Electron binary against the bench's fake bridge.
//
//   ARCHDUCTOR_BENCH_OFFSCREEN=1 PLAYWRIGHT=/path/to/playwright/index.mjs \
//     node scripts/perf/chat-scroll-smoke.mjs [turns=12]
//
// Wheel steps are deliberately small (35px): a trackpad delivers tens of
// pixels at a time, which is what the stick-to-bottom zone used to swallow.
import { fileURLToPath } from "node:url";
import path from "node:path";

const here = path.dirname(fileURLToPath(import.meta.url));
const desk = path.resolve(here, "../..");
const shots = path.resolve(desk, "../docs/screenshots/message-rail");
const { _electron: electron } = await import(process.env.PLAYWRIGHT ?? "playwright");

const TURNS = Number(process.argv[2] ?? 12);
const STEP = 35;

function fail(reason) {
  console.error(`FAIL: ${reason}`);
  process.exitCode = 1;
}

const env = Object.fromEntries(
  Object.entries(process.env).filter(([k]) => !k.startsWith("ARCHDUCTOR_")),
);
const app = await electron.launch({
  executablePath: `${desk}/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron`,
  args: [`${here}/bench-main.cjs`],
  cwd: desk,
  env: { ...env, ARCHDUCTOR_BENCH_OFFSCREEN: process.env.ARCHDUCTOR_BENCH_OFFSCREEN ?? "1" },
});
const page = await app.firstWindow();
await page.addInitScript({
  content: `window.__BENCH_CONFIG__ = ${JSON.stringify({ turns: TURNS, rpcDelayMs: 0 })};`,
});
await page.addInitScript({ path: `${here}/fakeBridge.js` });
page.on("pageerror", (e) => fail(`renderer error: ${e.message.split("\n")[0]}`));
await page.goto(`file://${desk}/dist/index.html`);
await page.waitForSelector(".row-name");
await page.evaluate(async () => {
  [...document.querySelectorAll(".row-name")]
    .find((e) => e.textContent.trim() === "Long Chat")
    .click();
  await new Promise((r) => setTimeout(r, 4000));
});

const scroller = page.locator(".chat-timeline-scroll");
const box = await scroller.boundingBox();
await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
const top = () =>
  page.evaluate(() => Math.round(document.querySelector(".chat-timeline-scroll").scrollTop));

const start = await top();
const up = [start];
for (let i = 0; i < 6; i++) {
  await page.mouse.wheel(0, -STEP);
  await page.waitForTimeout(140);
  up.push(await top());
}
console.log("up  :", up.join(" -> "));
if (up.at(-1) >= start) fail(`${STEP}px wheel steps did not move the chat up`);
if (up.some((t, i) => i > 0 && t > up[i - 1])) fail("the view was pulled back down mid-scroll");

const down = [await top()];
for (let i = 0; i < 4; i++) {
  await page.mouse.wheel(0, STEP);
  await page.waitForTimeout(140);
  down.push(await top());
}
console.log("down:", down.join(" -> "));
if (down.at(-1) <= down[0]) fail("scrolling down did not move the chat down");
if (Math.min(...down) < down[0] - STEP) fail("scrolling down threw the view towards the top");

// A scrollbar drag: a direct write must stand.
await page.evaluate(() => {
  document.querySelector(".chat-timeline-scroll").scrollTop = 0;
});
await page.waitForTimeout(600);
const dragged = await top();
console.log("drag:", dragged);
if (dragged > 200) fail(`a drag to the top was undone (landed at ${dragged})`);

// The rail: one compact stack, not ticks strewn down the whole column.
const rail = await page.evaluate(() => {
  const el = document.querySelector(".chat-message-rail");
  if (!el) return null;
  const ticks = [...el.querySelectorAll(".chat-message-rail-tick")];
  const ys = ticks.map((t) => t.getBoundingClientRect().top);
  const gaps = ys.slice(1).map((y, i) => Math.round(y - ys[i]));
  return { count: ticks.length, railHeight: Math.round(el.clientHeight), gaps };
});
console.log("rail:", JSON.stringify(rail));
if (!rail) fail("no rail rendered");
else {
  const span = rail.gaps.reduce((a, b) => a + b, 0);
  if (new Set(rail.gaps).size > 1) fail(`ticks are not evenly pitched: ${rail.gaps.join(",")}`);
  if (span > rail.railHeight * 0.6) {
    fail(`ticks still span ${span}px of a ${rail.railHeight}px rail instead of clustering`);
  }
}

await page.screenshot({ path: `${shots}/rail-after.png` });
// The same rail laid out the old way — tick y by the message's position in the
// conversation — for the before/after pair in the PR.
await page.evaluate(() => {
  const el = document.querySelector(".chat-message-rail");
  const ticks = [...el.querySelectorAll(".chat-message-rail-tick")];
  const h = el.clientHeight;
  ticks.forEach((t, i) => {
    t.style.top = `${Math.round((i / Math.max(1, ticks.length - 1)) * (h - 2))}px`;
  });
});
await page.screenshot({ path: `${shots}/rail-before.png` });

await app.close();
if (!process.exitCode) console.log("PASS: the chat scrolls by hand and the rail is one stack");
