const fs = require('node:fs/promises');
const path = require('node:path');

// The caller has already loaded the original offline app and verified its font
// and nine-letter fixture. Seek the browser animations, including SVG SMIL.
module.exports = async function capture(app, dest) {
  // Preserve the rendered production DOM. A script-free copy keeps snapshot
  // polling from reapplying the stored theme between measurement and capture.
  const dom = await app.evaluate(() => {
    const root = document.documentElement.cloneNode(true);
    for (const script of root.querySelectorAll('script')) script.remove();
    return '<!doctype html>' + root.outerHTML;
  });
  const page = await app.context().newPage();
  await page.route('http://127.0.0.1/motion-frame', route =>
    route.fulfill({ contentType: 'text/html; charset=utf-8', body: dom }));
  await page.goto('http://127.0.0.1/motion-frame');
  await page.evaluate(() => document.fonts.ready);
  const samples = [];
  async function frame(state, ms) {
    const measured = await page.evaluate(({ state, ms }) => {
      for (const a of document.getAnimations()) {
        a.pause();
        a.currentTime = ms;
      }
      for (const svg of document.querySelectorAll('svg.lake-filters')) {
        svg.pauseAnimations();
        svg.setCurrentTime(ms / 1000);
      }
      const letters = selector => [...document.querySelectorAll(selector)].map(node => {
        const c = getComputedStyle(node);
        return [Number(c.opacity), c.transform, c.filter];
      });
      const orb = pseudo => {
        const c = getComputedStyle(document.documentElement, pseudo);
        return [c.opacity, c.transform, c.clipPath];
      };
      return { state, ms, theme: document.documentElement.dataset.theme, upper: letters('#lake-current .lake-letter'),
        mirror: letters('#lake-text-reflection .lake-letter'),
        wings: letters('.lake-bird svg'),
        birds: [...document.querySelectorAll('.lake-bird svg')].map(e => e.getBoundingClientRect().toJSON()),
        ...(state === 'transition' && { old: orb('::view-transition-old(lake-orb)'),
          next: orb('::view-transition-new(lake-orb)'), root: orb('::view-transition-new(root)') }) };
    }, { state, ms });
    await page.screenshot({path:path.join(dest, state + '-' + ms + '.png'), animations:'allow'});
    samples.push(measured);
  }
  await page.evaluate(() => {
    for (const n of document.querySelectorAll('.lake-restored')) n.classList.remove('lake-restored');
  });
  for (const ms of [100,320,550,2400]) await frame('caption', ms);
  await page.emulateMedia({ reducedMotion:'reduce' });
  for (const ms of [100,2400]) await frame('reduced', ms);
  await page.emulateMedia({ reducedMotion:'no-preference' });
  await page.evaluate(() => {
    document.querySelector('#live-shell').classList.remove('speaking');
    document.documentElement.dataset.theme = 'light';
  });
  for (const ms of [10000,10325]) await frame('bird', ms);
  // Same named snapshots, origin and theme mutation as revealTheme in app.js.
  // Drive the browser transition directly to avoid the preferences.save command.
  await page.evaluate(async () => {
    const root = document.documentElement;
    root.dataset.theme = 'dark';
    const orb = document.querySelector('#lake-orb');
    const rect = orb.getBoundingClientRect();
    root.style.setProperty('--reveal-x', rect.x + rect.width / 2 + 'px');
    root.style.setProperty('--reveal-y', rect.y + rect.height / 2 + 'px');
    orb.style.viewTransitionName = 'lake-orb';
    for (const a of document.getAnimations()) { a.pause(); a.currentTime = 0; }
    const transition = document.startViewTransition(() => { root.dataset.theme = 'light'; });
    await transition.ready;
    for (const a of document.getAnimations()) a.pause();
  });
  for (const ms of [100,300,475,800]) await frame('transition', ms);
  await page.close();
  await fs.writeFile(path.join(dest, 'motion.json'), JSON.stringify(samples,null,2));
};
