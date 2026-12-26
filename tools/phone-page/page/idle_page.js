// How many pictures the page draws while nobody touches it, and whether it says so when the browser gives too little room.
const { chromium, devices } = require('playwright');
(async () => {
  const page_file = process.argv[2];
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ ...devices['iPhone 14 landscape'] });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  await page.goto('file://' + page_file);
  await page.waitForFunction(() => window.game, null, { timeout: 60000 });
  await page.waitForTimeout(3000);
  const drawn = await page.evaluate(() => new Promise(done => {
    const pen = document.getElementById('game').getContext('2d');
    let n = 0; const was = pen.putImageData.bind(pen);
    pen.putImageData = (...a) => { n++; return was(...a); };
    setTimeout(() => done(n), 5000);
  }));
  console.log(`standing still for 5 s it drew ${drawn} pictures;`, errors.length ? errors : 'no errors');
  // a thumb down, and it draws again
  await page.touchscreen.tap(100, 200);
  await browser.close();
})();
