// Dev-only, static markup. Never open the installed UI, a browser profile,
// the network or a streaming device. Print computed scene geometry, not pixels.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {chromium} = require('playwright');

(async () => {
  const ui = path.resolve(__dirname, '../../desktop/ui');
  const {lakeSceneMarkup} = await import(pathToFileURL(path.join(ui, 'lake-scene.mjs')).href);
  const cascade = ['styles.css','lake.css','lake-drawers.css','lake-redesign-main.css',
    'lake-redesign-settings.css','lake-redesign-voices.css','lake-redesign-obs.css'];
  const css = (await Promise.all(cascade.map(f => fs.readFile(path.join(ui,f),'utf8')))).join('\n');
  const browser = await chromium.launch({channel:'msedge',headless:true,
    args:['--disable-background-networking','--disable-sync']});
  try {
    const ctx = await browser.newContext({viewport:{width:1040,height:740},
      serviceWorkers:'block',reducedMotion:'reduce'});
    await ctx.route('**/*', r => r.abort());
    const page = await ctx.newPage();
    const frame = '<!doctype html><html data-step="main" data-theme="light"><style>' + css +
      ':root{--titlebar-h:40px}#live-shell.lake-mode{display:block;position:absolute;inset:40px 0 0;width:auto;height:auto}</style>' +
      '<main id="live-shell" class="lake-mode">' + lakeSceneMarkup() + '</main></html>';
    await page.setContent(frame, {waitUntil:'domcontentloaded'});
    const samples = await page.evaluate(() => {
      const shell = document.querySelector('#live-shell');
      const bounds = s => {
        const el = document.querySelector(s), style = getComputedStyle(el), r = el.getBoundingClientRect();
        return {centerX:r.x+r.width/2, transform:style.transform};
      };
      const wave = () => {
        const el = document.querySelectorAll('.lake-wave')[73], style=getComputedStyle(el);
        return [parseFloat(style.height),el.getBoundingClientRect().height];
      };
      const normal=wave();
      shell.classList.add('speaking'); const speaking=wave();
      shell.classList.add('speech-off-state'); const off=wave();
      return {clouds:['.cloud-one','.cloud-two','.cloud-three'].map(bounds),
        mist:['.mist-one','.mist-two'].map(bounds),
        birds:['.bird-one','.bird-two','.bird-three'].map(bounds),normal,speaking,off};
    });
    assert.deepEqual(samples.clouds.map(x => x.centerX), [220,570,940]);
    assert.deepEqual(samples.mist.map(x => x.centerX), [200,820]);
    assert.ok(samples.birds.every(x => x.centerX < 0 && x.transform === 'none'));
    for (const [natural,shown] of [samples.normal,samples.speaking]) assert.equal(natural,shown);
    assert.ok(Math.abs(samples.off[1] / samples.off[0] - 0.04)<1e-5);
    console.log(JSON.stringify({browser:browser.version(),...samples}));
  } finally { await browser.close(); }
})().catch(err => { console.error(err);process.exitCode=1; });
