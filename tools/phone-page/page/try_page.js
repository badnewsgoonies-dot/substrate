// Opens the page as a phone would and walks about with two thumbs: node try_page.js PAGE OUT_FOLDER [slow]
const { chromium, devices } = require('playwright');
const fs = require('fs');
const [, , page_, out, slow] = process.argv;
fs.mkdirSync(out, { recursive: true });
(async () => {
  const browser = await chromium.launch();
  for (const name of ['iPhone 14 landscape', 'iPhone 14', 'computer']) {
    const phone = devices[name];
    const context = await browser.newContext(phone ? { ...phone } : { viewport: { width: 1100, height: 760 } });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', e => errors.push(String(e)));
    page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
    const cdp = await context.newCDPSession(page);
    if (slow) await cdp.send('Emulation.setCPUThrottlingRate', { rate: +slow });
    const tag = name.replace(/ /g, '-');
    let t0 = Date.now();
    await page.goto('file://' + page_);
    await page.screenshot({ path: `${out}/${tag}-0-opening.png` });
    await page.waitForFunction(() => window.game && typeof window.game.is_out === 'function' && window.game.is_out() || /memory|run the game/.test(document.getElementById('says').textContent), null, { timeout: 60000 });
    console.log(name, `open after ${Date.now() - t0} ms;`, await page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio, game.width].join(' ')));
    await page.waitForTimeout(400);
    await page.screenshot({ path: `${out}/${tag}-1-start.png` });
    const where = () => page.evaluate(() => { const g = window.game; return { x: +g.at_x().toFixed(2), y: +g.at_y().toFixed(2), a: +g.facing().toFixed(2), out: g.is_out(), wide: g.wide(), MB: Math.round(g.memory.buffer.byteLength / 1e6) }; });
    console.log('  start', JSON.stringify(await where()));
    const size = page.viewportSize();
    if (phone) {
      const [L, R, Y] = [size.width * 0.2, size.width * 0.75, size.height * 0.75];
      const touch = (type, points) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: points.map(([x, y, id]) => ({ x, y, id })) });
      // both thumbs at once: walk ahead, and turn a little to the right and back
      await touch('touchStart', [[L, Y, 0]]);
      await touch('touchMove', [[L, Y - 58, 0]]);
      await page.waitForTimeout(900);
      await touch('touchStart', [[L, Y - 58, 0], [R, Y, 1]]);
      for (let i = 1; i <= 10; i++) { await touch('touchMove', [[L, Y - 58, 0], [R + 4 * i, Y, 1]]); await page.waitForTimeout(16); }
      await page.screenshot({ path: `${out}/${tag}-2-walking.png` });
      for (let i = 10; i >= 0; i--) { await touch('touchMove', [[L, Y - 58, 0], [R + 4 * i, Y, 1]]); await page.waitForTimeout(16); }
      await touch('touchEnd', [[L, Y - 58, 0]]);
      await page.waitForTimeout(700);
      await touch('touchEnd', []);
      const there = await where();
      await page.waitForTimeout(300);
      const after = await where();
      console.log('  walked to', JSON.stringify(there), 'and stands', JSON.stringify(after) === JSON.stringify(there) ? 'still' : JSON.stringify(after));
      await page.screenshot({ path: `${out}/${tag}-3-after.png` });
      // in at the door and out again
      await page.evaluate(() => window.game.put(6.75, 1.0, -Math.PI / 2));
      await page.waitForTimeout(200);
      console.log('  button:', await page.textContent('#use'), await page.isVisible('#use'));
      await page.screenshot({ path: `${out}/${tag}-4-door.png` });
      const at = await page.locator('#use').boundingBox();
      await touch('touchStart', [[L, Y, 0]]);
      await touch('touchStart', [[L, Y, 0], [at.x + at.width / 2, at.y + at.height / 2, 1]]);
      await page.waitForTimeout(80);
      await touch('touchEnd', [[L, Y, 0]]);
      await touch('touchEnd', []);
      await page.waitForTimeout(500);
      console.log('  inside', JSON.stringify(await where()), 'button shown:', await page.isVisible('#use'));
      await page.screenshot({ path: `${out}/${tag}-5-inside.png` });
      await page.evaluate(() => window.game.put(10.5, 14.0, Math.PI / 2));
      await page.waitForTimeout(300);
      console.log('  button:', await page.textContent('#use'), await page.isVisible('#use'));
      await page.tap('#use');
      await page.waitForTimeout(400);
      console.log('  out', JSON.stringify(await where()));
      if (name.includes('landscape')) {   // turned upright, everything moves along
        await page.setViewportSize({ width: size.height, height: size.width });
        await page.waitForTimeout(300);
        await page.screenshot({ path: `${out}/${tag}-6-turned.png` });
      }
    } else {
      await page.keyboard.down('KeyW'); await page.keyboard.down('ShiftLeft');
      await page.waitForTimeout(1000);
      await page.keyboard.up('KeyW'); await page.keyboard.up('ShiftLeft');
      console.log('  walked to', JSON.stringify(await where()));
      await page.keyboard.down('ArrowLeft'); await page.waitForTimeout(500); await page.keyboard.up('ArrowLeft');
      console.log('  turned to', JSON.stringify(await where()));
      await page.mouse.move(600, 400); await page.mouse.down(); await page.mouse.move(700, 400, { steps: 5 }); await page.mouse.up();
      await page.waitForTimeout(100);
      console.log('  dragged to', JSON.stringify(await where()));
      await page.screenshot({ path: `${out}/${tag}-2-walked.png` });
    }
    // how long the page takes over a frame
    const ms = await page.evaluate(() => new Promise(done => { const g = window.game, step = g.step; let n = 0, sum = 0; const each = () => { const t = performance.now(); g.step(0, 0, 0, 0, 0); sum += performance.now() - t; ++n < 40 ? requestAnimationFrame(each) : done(sum / n); }; each(); }));
    console.log(`  ${ms.toFixed(1)} ms of work a picture;`, JSON.stringify(await where()), errors.length ? 'ERRORS ' + errors.join(' | ') : 'no errors');
    await context.close();
  }
  await browser.close();
})();
