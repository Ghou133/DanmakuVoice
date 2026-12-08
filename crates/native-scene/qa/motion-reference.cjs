const fs=require('node:fs/promises'),path=require('node:path');
const {pathToFileURL}=require('node:url');
const {chromium}=require('playwright');
(async()=>{
  const out=process.argv[2];
  if (!out) throw Error('usage: node motion-reference.cjs OUTPUT-DIRECTORY [DPR] [TIME-MS...]');
  const dpr=Number(process.argv[3]||2);
  const msValues=process.argv.length>4 ? process.argv.slice(4).map(Number) : [0,1800,14960,15640];
  if (![1,1.25,1.5,2].includes(dpr)||msValues.some(t=>!Number.isInteger(t)||t<0||t>60000)) throw Error('unsupported DPR / timeline range (0..60000ms)');
  const root=path.resolve(__dirname,'../../..');
  const ui=path.join(root,'crates/desktop/ui');
  const {lakeSceneMarkup}=await import(pathToFileURL(path.join(ui,'lake-scene.mjs')).href);
  const css=(await Promise.all(['styles.css','lake.css','lake-drawers.css','lake-redesign-main.css','lake-redesign-settings.css','lake-redesign-voices.css','lake-redesign-obs.css'].map(f=>fs.readFile(path.join(ui,f),'utf8')))).join('\n');
  const doc='<!doctype html><html lang="zh-CN" data-theme="dark" data-step="main"><head><meta charset="utf-8"><style>'+css+'</style>'+
    '<style>html,body{margin:0;overflow:hidden;width:100%;height:100%}:root{--titlebar-h:40px}#titlebar{position:absolute;inset:0 0 auto;height:40px;z-index:1}#live-shell.lake-mode{display:block;position:absolute;inset:40px 0 0;width:auto;height:auto}#titlebar::after{display:none!important}</style></head><body>'+
    '<header id="titlebar" class="titlebar"></header><main id="live-shell" class="lake-mode">'+lakeSceneMarkup()+'</main></body></html>';
  const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--disable-sync']});
  try{
    const context=await browser.newContext({viewport:{width:1040,height:740},deviceScaleFactor:dpr,serviceWorkers:'block'});
    await context.route('**/*',route=>route.abort());
    const page=await context.newPage();
    await page.setContent(doc,{waitUntil:'domcontentloaded'});
    const frames=[];
    await fs.mkdir(out,{recursive:true});
    for(const ms of msValues){
      const state=await page.evaluate(t=>{
        for(const a of document.getAnimations()){a.pause();a.currentTime=t;}
        const select=(s,pseudo)=>{const e=document.querySelector(s),c=getComputedStyle(e,pseudo),r=e.getBoundingClientRect();
          const m=new DOMMatrix(c.transform==='none'?undefined:c.transform);
          return {rect:[r.x,r.y,r.width,r.height],matrix:[m.a,m.b,m.c,m.d,m.e,m.f],opacity:Number(c.opacity)};
        };
        return {meteor:select('.lake-shooting-star'),ripples:['one','two','three'].map(k=>select('.ripple-'+k)),shimmer:select('.lake-reflection','::before')};
      },ms);
      const shot='legacy-night-'+ms+'.png';
      await page.screenshot({path:path.join(out,shot),animations:'allow'});
      frames.push({ms,shot,...state});
    }
    await fs.writeFile(path.join(out,'reference.json'),JSON.stringify({kind:'legacy-scenery-css-motion',browser:browser.version(),dpr,frames},null,2));
  }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
