// Walks the page's player round a route as a phone would hold it, and says what the game holds on the way:
//   node walk_page.js PAGE [slow] X Y X Y …     (game coordinates; the player turns right round at every step)
const { chromium, devices } = require('playwright');
const [, , page_, slow, ...spots] = process.argv;
(async () => {
  const browser = await chromium.launch();
  const context = await browser.newContext({ ...devices['iPhone 14 landscape'] });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
  const cdp = await context.newCDPSession(page);
  if (+slow > 1) await cdp.send('Emulation.setCPUThrottlingRate', { rate: +slow });
  const t0 = Date.now();
  await page.goto('file://' + page_);
  await page.waitForFunction(() => window.game && typeof window.game.is_out === 'function' && window.game.is_out() || /memory|run the game/.test(document.getElementById('says').textContent), null, { timeout: 120000 });
  console.log(`open after ${Date.now() - t0} ms; says: ${await page.textContent('#says')}`);
  const route = [];
  for (let i = 0; i + 3 < spots.length; i += 2) {
    const [x0, y0, x1, y1] = spots.slice(i, i + 4).map(Number), n = Math.ceil(Math.hypot(x1 - x0, y1 - y0) / 0.5);
    for (let k = 0; k < n; k++) route.push([x0 + (x1 - x0) * k / n, y0 + (y1 - y0) * k / n]);
  }
  // at each half metre: stand there, and turn right round in twelve pictures, as fast as the page draws them
  const report = await page.evaluate(async route => {
    const g = window.game, out = [];
    let worst = 0, soft = 0, frames = 0, most = 0, mostHeld = 0;
    for (let i = 0; i < route.length; i++) {
      const [x, y] = route[i];
      let slowest = 0, sum = 0;
      for (let k = 0; k < 12; k++) {
        g.put(x, y, k * Math.PI / 6);
        const t = performance.now();
        g.step(0, 0, 0, 0, 0);
        const ms = performance.now() - t;
        slowest = Math.max(slowest, ms); sum += ms; frames++;
        await new Promise(next => setTimeout(next));
      }
      worst = Math.max(worst, slowest);
      const [mem, held] = [g.memory.buffer.byteLength / 1e6, g.held() / 1e6];
      most = Math.max(most, mem); mostHeld = Math.max(mostHeld, held);
      if (i % 20 === 0 || i === route.length - 1) out.push(`${x.toFixed(1).padStart(6)} ${y.toFixed(1).padStart(6)}: held ${held.toFixed(0).padStart(4)} MB, memory ${mem.toFixed(0).padStart(4)} MB, a picture ${(sum / 12).toFixed(1).padStart(5)} ms, the slowest ${slowest.toFixed(1).padStart(5)}, ${g.wide()} wide`);
    }
    out.push(`most held ${mostHeld.toFixed(0)} MB, most memory ${most.toFixed(0)} MB, slowest picture ${worst.toFixed(1)} ms over ${frames} pictures`);
    return out;
  }, route);
  console.log(report.join('\n'));
  console.log(errors.length ? 'ERRORS ' + errors.join(' | ') : 'no errors');
  await browser.close();
})();
