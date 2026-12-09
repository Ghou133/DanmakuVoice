// Render genuine old app.js/real CSS with a strictly local, invented, read-only
// snapshot. Every URL is intercepted. No socket, profiles, third-party HTTP or cookies.
const fs=require('node:fs/promises'),path=require('node:path'),assert=require('node:assert/strict');
const {chromium}=require('playwright');
(async()=>{
 const dest=process.argv[2];if(!dest)throw Error('Usage: node legacy-app.cjs OUTPUT-DIR');
 const root=path.resolve(__dirname,'../../..'),ui=path.join(root,'crates/desktop/ui');
 const typeProbe = process.argv[3] === '--typography';
 const lang = typeProbe ? process.argv[4] : 'zh-CN', dpr = typeProbe ? Number(process.argv[5]) : 2;
 const body='湖面映着一轮月亮。',viewer='预览甲',now=Date.parse('2026-12-08T20:00:03+08:00');
 const e={platform_event_id:'scene-fixture-1',room_id:999,observed_at_ms:now,kind:'danmaku',user_id:501,user_name:viewer,message:body,avatar_url:null};
 const view={config_revision:1,onboarding_done:true,network_disabled:true,app_version:'0.3.8',
  preferences:{language:lang,appearance:'dark',scale:1,master_volume:1,tts_enabled:true,broadcast_console:false},
  setup:{room_id:999,tts_enabled:true,mode:'account',uid:42},live_settings:{room_id:999,gift_merge:{enabled:false}},
  live:{running:true,state:'connected',room_id:999,received:1,events:[e],audience:{active:true,live_status:1,loading:false,page:1,has_more:false,users:[]}},
  live_history:{session_id:'visual-fixture',room_id:999,started_at_ms:now-1000,messages:1,unique_viewers:1},
  queue:{current:{id:3,origin:'live',user_name:viewer,text:body},pending:[],history:[]},playback:{job_id:3,played_ms:550,queued_ms:1000},
  rules:{default_preset_id:null,preferred_presets:{},user_words:[]},connections:[],presets:[],bindings:[],assets:[],devices:[],local_services:{},
  account:{user_id:42,name:'离线测试'},qr:{status:'idle'},status:{},broadcast:{room:{room_id:999,title:'测试',live_status:1},areas:[],busy:false,has_stream_key:false,face_image:null,last_session:null,session_active:true},
  obs:{settings:{enabled:false},has_password:false,status:{state:'idle'}},overlay:{settings:{enabled:false},running:false,clients:[]},chat_send:{busy:false,emoticons:[]},moderation:{busy:false}};
 const browser=await chromium.launch({channel:'msedge',headless:true,args:['--disable-background-networking','--disable-sync']});
 try{const ctx=await browser.newContext({viewport:{width:1040,height:740},deviceScaleFactor:dpr,locale:lang,timezoneId:'Asia/Shanghai',serviceWorkers:'block'});
  const list=new Set(await fs.readdir(ui));const fonts=new Set(await fs.readdir(path.join(ui,'fonts')));
  await ctx.route('**/*',async r=>{const u=new URL(r.request().url());
    if(u.origin!=='http://127.0.0.1'||r.request().method()!=='GET')return r.abort();
    let name=u.pathname==='/'?'index.html':u.pathname.slice(1);if(fonts.has(name)&&name.endsWith('.woff2'))name='fonts/'+name; if(!list.has(name)&&!(name.startsWith('fonts/')&&fonts.has(name.slice(6))))return r.abort();
    const ext=path.extname(name);const type={'.html':'text/html; charset=utf-8','.js':'application/javascript; charset=utf-8','.mjs':'application/javascript; charset=utf-8','.css':'text/css; charset=utf-8','.woff2':'font/woff2','.png':'image/png'}[ext];
    if(!type)return r.abort();await r.fulfill({contentType:type,body:await fs.readFile(path.join(ui,name))});
  });
  const page=await ctx.newPage();await page.clock.setFixedTime(now);
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.exposeFunction('offlineRead',async(cmd,args)=>{
    if(cmd==='ui_activity')return true;if(cmd==='snapshot')return structuredClone(view);
    throw Error('No commands allowed in screenshot fixture: '+cmd+':'+String(args?.action||''));
  });
  await page.addInitScript(()=>{window.__TAURI__={core:{invoke:(c,a)=>window.offlineRead(c,a)},event:{listen:async()=>()=>{}}};});
  await page.goto('http://127.0.0.1/');await page.locator('#lake-current .lake-message-text').waitFor({timeout:10000});
  await page.evaluate(async()=>{await document.fonts.ready;for(const a of document.getAnimations()){a.pause();
    const target=a.effect?.target;const caption=target instanceof Element && target.closest('#lake-current,#lake-text-reflection');a.currentTime=caption?12000:0;
  }});
  if (typeProbe) return await require('./typography-reference.cjs')(page, dest);
  const pick=await page.evaluate(()=>{
    const el=document.querySelector('#lake-current .lake-message-text'),ref=document.querySelector('#lake-text-reflection');
    const measure=x=>{const r=x.getBoundingClientRect();return {text:x.textContent,x:r.x,y:r.y,w:r.width,h:r.height,letters:x.querySelectorAll('.lake-letter').length,unread:x.querySelectorAll('.lake-unread').length};};
    return {fontFaces:[...document.fonts].filter(f=>f.status==='loaded').map(f=>({family:f.family,weight:f.weight})),upper:measure(el),mirror:measure(ref)};
  });
  assert.ok(pick.fontFaces.some(f=>f.family.replaceAll('\u0022','')==='DanmakuVoice Serif SC' && f.weight==='700'),'reference must load original bold font');assert.equal(pick.upper.text,body);assert.equal(pick.mirror.text,body);assert.equal(pick.upper.letters,9);assert.equal(pick.mirror.unread,4);assert.equal(pick.upper.unread,pick.mirror.unread);
  assert.deepEqual(errors,[]);await fs.mkdir(dest,{recursive:true});await page.screenshot({path:path.join(dest,'legacy-fixture.png')});
  await fs.writeFile(path.join(dest,'legacy-fixture.json'),JSON.stringify({type:'isolated actual legacy application',browser:browser.version(),dpr:2,progress:0.55,...pick},null,2));
  if (process.argv.includes('--motion')) await require('./motion-storyboard.cjs')(page,dest);
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
