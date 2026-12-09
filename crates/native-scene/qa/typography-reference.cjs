const fs = require('node:fs/promises');
const path = require('node:path');

module.exports = async function capture(page, dest) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('DOM.enable');
  await cdp.send('CSS.enable');
  const samples = {};
  async function sample(role, selector) {
    const el = page.locator(selector).first();
    await el.waitFor();
    await page.evaluate(() => document.fonts.ready);
    samples[role] = await el.evaluate(el => {
      const css = getComputedStyle(el);
      const range = document.createRange();
      range.selectNodeContents(el);
      return {
        text: el.innerText, family: css.fontFamily, weight: css.fontWeight,
        style: css.fontStyle, size: css.fontSize, spacing: css.letterSpacing,
        lineHeight: css.lineHeight, bounds: range.getBoundingClientRect().toJSON()
      };
    });
    const {root} = await cdp.send('DOM.getDocument');
    const {nodeId} = await cdp.send('DOM.querySelector', {nodeId: root.nodeId, selector});
    samples[role].faces = (await cdp.send('CSS.getPlatformFontsForNode', {nodeId})).fonts;
  }
  await fs.mkdir(dest, {recursive: true});
  await sample('brand', '[data-titlebar-name]');
  await sample('date', '#lake-date-time');
  await page.locator('[data-action="settings.open"]').first().evaluate(e => e.click());
  await sample('homeRow', '.lake-home-row strong');
  await sample('homeDetail', '.lake-home-row small');
  await sample('avatar', '.lake-home-graphic .s-avatar');
  await page.locator('[data-action="settings.tab"][data-id="readings"]').evaluate(e => e.click());
  await page.locator('.lake-readings-empty h3').waitFor();
  await page.evaluate(() => { for (const a of document.getAnimations()) if (a.effect.getTiming().iterations !== Infinity) a.finish(); });
  await sample('title', '#settings-title span');
  await sample('subtitle', '#settings-title i');
  await sample('empty', '.lake-readings-empty h3');
  await sample('body', '.lake-readings-empty p');
  await page.screenshot({path: path.join(dest, 'readings.png')});
  // A neutral paint surface keeps translucency and theme contrast out of the
  // glyph comparison. The real page screenshot and DOM ranges stay separate.
  for (const [role, sample] of Object.entries(samples)) {
    const swatch = await page.evaluateHandle(s => {
      const el = document.createElement('span');
      Object.assign(el.style, {
        position: 'fixed', left: '0', top: '0', padding: '4px', zIndex: '2147483647',
        fontFamily: s.family, fontSize: s.size, fontStyle: s.style, fontWeight: s.weight,
        letterSpacing: s.spacing, lineHeight: s.lineHeight, color: 'white',
        background: 'black', whiteSpace: 'pre', pointerEvents: 'none'
      });
      el.textContent = s.text;
      document.documentElement.append(el);
      return el;
    }, sample);
    // A modal dialog may paint above an element in the root stacking context.
    await page.evaluate(el => { el.popover = 'manual'; el.style.margin = '0'; el.style.border = '0'; el.style.inset = '0 auto auto 0'; el.showPopover(); }, swatch);
    await swatch.asElement().screenshot({path: path.join(dest, role + '.png')});
    await swatch.evaluate(el => el.remove());
    await swatch.dispose();
  }
  await fs.writeFile(path.join(dest, 'legacy.json'), JSON.stringify({
    browser: page.context().browser().version(), lang: await page.locator('html').getAttribute('lang'),
    dpr: await page.evaluate(() => devicePixelRatio), samples
  }, null, 2));
};
