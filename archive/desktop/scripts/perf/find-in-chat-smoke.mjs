// Electron smoke for find-in-chat over a long history.
//
// The chat column is virtualized and the projection pull is windowed, so a
// term that appears only in the second turn of a 2,000-turn chat is in neither
// the DOM nor the renderer's store when the chat opens. This drives the real
// built renderer in the real Electron binary against the bench's fake bridge
// (scripts/perf/fakeBridge.js) and checks that find reaches it anyway and
// scrolls it into view.
//
//   PLAYWRIGHT=/path/to/playwright/index.mjs node scripts/perf/find-in-chat-smoke.mjs [turns=2000]
//
// Exits non-zero with a reason when any step fails.
import { fileURLToPath } from "node:url";
import path from "node:path";

const here = path.dirname(fileURLToPath(import.meta.url));
const desk = path.resolve(here, "../..");
const { _electron: electron } = await import(process.env.PLAYWRIGHT ?? "playwright");

const TURNS = Number(process.argv[2] ?? 2000);
const NEEDLE = "EARLY-ONLY-NEEDLE-long-chat";
const TIMEOUT_MS = 120000;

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
  env,
});
const page = await app.firstWindow();
await page.addInitScript({
  content: `window.__BENCH_CONFIG__ = ${JSON.stringify({ turns: TURNS, rpcDelayMs: 0 })};`,
});
await page.addInitScript({ path: `${here}/fakeBridge.js` });
page.on("pageerror", (e) => fail(`renderer error: ${e.message.split("\n")[0]}`));
await page.goto(`file://${desk}/dist/index.html`);
await page.waitForSelector(".row-name");

// Open the long chat and let it settle at its newest message.
await page.evaluate(async () => {
  [...document.querySelectorAll(".row-name")]
    .find((e) => e.textContent.trim() === "Long Chat")
    .click();
  await new Promise((r) => setTimeout(r, 5000));
});

const before = await page.evaluate((needle) => {
  const sc = document.querySelector(".chat-timeline-scroll");
  return {
    rows: sc?.querySelector(".chat-messages")?.children.length ?? 0,
    inDom: (sc?.innerText ?? "").includes(needle),
    reveal: document.querySelector(".chat-timeline-reveal-older")?.textContent ?? null,
  };
}, NEEDLE);
console.log("opened:", JSON.stringify(before));
if (before.inDom) fail("the marker was already rendered — the fixture is not exercising the search");
if (before.reveal == null) fail("the thread was fully fetched — nothing older for find to pull in");

await page.keyboard.press("Meta+f");
if (!(await page.locator(".chat-find-input").count())) {
  fail("mod+f did not open the find bar");
  await app.close();
  process.exit(process.exitCode ?? 1);
}
await page.locator(".chat-find-input").fill(NEEDLE);

// The match is in history the renderer has not pulled yet: the search widens
// the projection a page at a time, so give it room.
const found = await page.evaluate(
  async ({ needle, timeout }) => {
    const t0 = performance.now();
    for (;;) {
      const count = document.querySelector(".chat-find-count")?.textContent ?? "";
      const row = document.querySelector(".chat-row-find-active");
      if (row && /\d+ of \d+$/.test(count)) {
        const sc = document.querySelector(".chat-timeline-scroll");
        const r = row.getBoundingClientRect();
        const v = sc.getBoundingClientRect();
        return {
          ms: Math.round(performance.now() - t0),
          count,
          inView: r.top < v.bottom && r.bottom > v.top,
          text: row.textContent.includes(needle),
          rows: sc.querySelector(".chat-messages").children.length,
          domNodes: document.getElementsByTagName("*").length,
        };
      }
      if (performance.now() - t0 > timeout) return { timedOut: true, count };
      await new Promise((r) => setTimeout(r, 250));
    }
  },
  { needle: NEEDLE, timeout: TIMEOUT_MS },
);
console.log("found:", JSON.stringify(found));

if (found.timedOut) fail(`no match within ${TIMEOUT_MS}ms (count said "${found.count}")`);
else {
  if (!found.text) fail("the highlighted row does not hold the marker");
  if (!found.inView) fail("the match was not scrolled into view");
  if (found.rows > 60) fail(`the column stopped being virtualized (${found.rows} rows mounted)`);
}

const after = await page.evaluate(() => ({
  reveal: document.querySelector(".chat-timeline-reveal-older")?.textContent ?? null,
}));
console.log("after:", JSON.stringify(after));
if (after.reveal != null) fail(`older history was still withheld after the search (${after.reveal})`);

// Escape closes it again.
await page.keyboard.press("Escape");
if (await page.locator(".chat-find").count()) fail("Escape did not close the find bar");

await app.close();
if (!process.exitCode) console.log("PASS: find reached a match only present in early history");
