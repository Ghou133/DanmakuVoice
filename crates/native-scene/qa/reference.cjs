// Development only. Captures the production lake markup + stylesheet cascade, not
// user content. No IPC, credentials, installed browser profiles, or remote requests.
const fs = require('node:fs/promises');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {chromium} = require('playwright');

(async () => {
  const out = process.argv[2];
  const dpr=Number(process.argv[3]||1); if (![1,1.25,1.5,2].includes(dpr)) throw Error('unsupported test DPR');
  if (!out) throw new Error('Usage: node reference.cjs OUTPUT-DIRECTORY');
  const root = path.resolve(__dirname, '../../..');
  const ui = path.join(root, 'crates/desktop/ui');
  const {lakeSceneMarkup} = await import(pathToFileURL(path.join(ui, 'lake-scene.mjs')).href);
  const css = (await Promise.all(['styles.css','lake.css','lake-drawers.css','lake-redesign-main.css','lake-redesign-settings.css','lake-redesign-voices.css','lake-redesign-obs.css'].map(f=>fs.readFile(path.join(ui,f),'utf8')))).join('\n');
  const records = [];
  await fs.mkdir(out,{recursive:true});
  const browser = await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--disable-sync']});
  try {
    for (const [width,height] of [[1040,740],[780,580]]) {
      const ctx = await browser.newContext({viewport:{width,height}, deviceScaleFactor:dpr, locale:'zh-CN', timezoneId:'UTC', serviceWorkers:'block',reducedMotion:'no-preference'});
      try {
        await ctx.route('**/*',route=>route.abort());
        const page = await ctx.newPage();
        for (const theme of ['light','dark']) for(const depth of ['surface','deep']){
          // Freeze all CSS animations at active time 0: their authored negative
          // delays are still in effect, as in the deterministic native scene.
          const doc = '<!doctype html><html lang="zh-CN" data-theme="'+theme+'" data-step="main"><head><meta charset="utf-8"><style>'+css+'</style>'+
             '<style>html,body{margin:0;overflow:hidden;width:100%;height:100%}:root{--titlebar-h:40px}#titlebar{position:absolute;inset:0 0 auto;height:40px;z-index:1}#live-shell.lake-mode{display:block;position:absolute;inset:40px 0 0;width:auto;height:auto}#titlebar::after{display:none!important}</style></head><body>'+
             '<header id="titlebar" class="titlebar"></header><main id="live-shell" class="lake-mode '+(depth==='deep'?'lake-deep':'')+'">'+lakeSceneMarkup()+'</main></body></html>';
          await page.setContent(doc,{waitUntil:'domcontentloaded'});
          const anchor = await page.evaluate(()=>{for(const a of document.getAnimations()){a.pause();a.currentTime=0;}
             const shell=document.querySelector('#live-shell').getBoundingClientRect(),h=document.querySelector('.lake-horizon').getBoundingClientRect(),orb=document.querySelector('.lake-orb').getBoundingClientRect();
             return {shellTop:shell.top,horizonY:h.top,orb:[orb.x,orb.y,orb.width,orb.height],titlebarH:document.querySelector('#titlebar').getBoundingClientRect().height};});
          const targetY=height*(depth==='deep'?96:476)/740;
          if(Math.abs(anchor.horizonY-targetY)>1 || Math.abs(anchor.shellTop-40)>0.1)throw Error('invalid reference fixture: '+JSON.stringify(anchor));
          const name=theme+'-'+depth+'-'+width+'x'+height+'.png';
          await page.screenshot({path:path.join(out,name), animations:'allow',caret:'hide'});
          records.push({name,theme,depth,width,height,dpr,...anchor});
        }
      } finally {await ctx.close();}
    }
    await fs.writeFile(path.join(out,'reference.json'),JSON.stringify({kind:'legacy-scenery-only',browser:browser.version(),cssTimeMs:0,records},null,2));
  } finally {await browser.close();}
})().catch(err=>{console.error(err);process.exitCode=1;});
