import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {runInNewContext} from 'node:vm';
import * as model from './model.mjs';

// Run the actual dashboard module with controlled browser and network primitives.
const source=readFileSync(new URL('./app.mjs',import.meta.url),'utf8')
  .replace(/} from '\.\/model\.mjs';/, '}=model;')
  .replace(/^import \{/, 'const {');
const indexHtml=readFileSync(new URL('./index.html',import.meta.url),'utf8');
const ids=[...indexHtml.matchAll(/\bid="([^"]+)"/g)].map(([,id])=>id);
const navKeys=[...new Set([...indexHtml.matchAll(/\bdata-nav="([^"]+)"/g)].map(([,key])=>key))];
const reply=(data={},status=200)=>({ok:status<400,status,json:async()=>data});
const pending=()=>Promise.withResolvers();
const bootstrap={accounts:[],presets:{presets:{}},servers:{},defaults:{},fast:{}};
const world={accounts:[],detail:null};
class Element {
  children=[];dataset={};handlers={};attrs=new Map();parent=null;
  hidden=false;open=false;value='';tagName='';options=[];classList={toggle(){}};
  constructor(text=''){this.text=text;}
  setAttribute(k,v){this.attrs.set(k,v);}
  getAttribute(k){return this.attrs.get(k);}
  removeAttribute(k){this.attrs.delete(k);}
  addEventListener(type,handler){(this.handlers[type]??=[]).push(handler);}
  emit(type,args={}){return Promise.all((this.handlers[type]||[]).map(fn=>fn({target:this,currentTarget:this,preventDefault(){},...args})));}
  append(...nodes){for(const node of nodes){if(node instanceof Element)node.parent=this;this.children.push(node);}}
  replaceChildren(...nodes){this.children.forEach(n=>{if(n instanceof Element)n.parent=null;});this.children=[];this.text='';this.append(...nodes);}
  get textContent(){return this.text+this.children.map(n=>n.textContent??String(n)).join('');}
  set textContent(text){this.replaceChildren();this.text=text;}
  contains(node){return this===node||this.children.some(n=>n.contains?.(node));}
  remove(){if(this.parent){this.parent.children=this.parent.children.filter(n=>n!==this);this.parent=null;}}
  querySelector(sel){
    const target=sel.toUpperCase();
    for(const child of this.children){
      if(!(child instanceof Element))continue;
      if(child.tagName===target)return child;
      const found=child.querySelector(sel);
      if(found)return found;
    }
    return null;
  }
  matches(){return false;}
  showModal(){this.open=true;}
  close(){this.open=false;this.onclose?.();}
}
async function dashboard(fetchOverride){
  const elements=new Map(ids.map(id=>[id,new Element()])), timers=new Map(), sockets=[], storage=new Map();
  const navButtons=new Map(navKeys.map(key=>{const el=new Element();el.dataset.nav=key;el.tagName='BUTTON';return [key,el];}));
  let nextTimer=0;
  class Socket {
    static CONNECTING=0;static OPEN=1;
    readyState=0;closed=0;
    constructor(url){this.url=url;sockets.push(this);}
    close(){this.closed++;this.readyState=3;this.onclose?.();}
  }
  const context={model,AbortController,URL,Node:Element,WebSocket:Socket,sessionStorage:storage,localStorage:storage,
    window:{},location:{origin:'https://dashboard.invalid'},
    document:{getElementById:id=>elements.get(id)||null,documentElement:new Element(),activeElement:new Element(),
      querySelectorAll:sel=>sel==='[data-nav]'?[...navButtons.values()]:[],
      createElement:tag=>{const el=new Element();el.tagName=String(tag||'').toUpperCase();return el;},
      createElementNS:()=>new Element(),createTextNode:text=>new Element(text),addEventListener(){}},
    setTimeout(fn,delay){const id=++nextTimer;timers.set(id,{fn,delay});return id;},clearTimeout:id=>timers.delete(id),
    fetch:(url,options)=>fetchOverride?.(url,options)??Promise.resolve(
      url==='./schema.json'?reply([{}]):url==='/api/session'?reply({error:'No session'},401):
      url==='/api/bootstrap'?reply(bootstrap):url.startsWith('/api/world')?reply(world):reply({ticket:'test-ticket'}))};
  storage.getItem=key=>storage.get(key);storage.setItem=(key,value)=>storage.set(key,value);storage.removeItem=key=>storage.delete(key);
  const app=await runInNewContext(`(async()=>{${source}\nreturn {S,api,perform,showLogin,connectSocket,loadWorld,renderDetail,toast,confirmDialog};})()`,context);
  app.S.loggedIn=true;
  return {...app,elements,navButtons,timers,sockets,storage};
}

test('timeout covers body streaming and releases the initiating control',async()=>{
  let signal;const bodyStarted=pending();
  const app=await dashboard((url,options)=>{
    if(url!=='/api/hang')return;
    signal=options.signal;
    return Promise.resolve({ok:true,status:200,json:()=>new Promise((_,reject)=>{bodyStarted.resolve();signal.throwIfAborted();signal.addEventListener('abort',()=>reject(signal.reason),{once:true});})});
  });
  const button=new Element();
  const action=app.perform(()=>app.api('hang'),'write',button);
  assert.equal(button.getAttribute('aria-busy'),'true');
  await bodyStarted.promise;
  app.timers.values().find(t=>t.delay===15000).fn();
  await action;
  assert.equal(signal.aborted,true);
  assert.equal(button.getAttribute('aria-busy'),undefined);
  assert.match(app.elements.get('toasts').textContent,/15 giây/);
  let ran=false;
  await app.perform(()=>{ran=true;});
  assert.equal(ran,true);
});

test('conflicting commands wait for retry but disjoint accounts and reads are usable',async()=>{
  const app=await dashboard(), held=pending(), first=new Element(), other=new Element();
  const active=app.perform(()=>held.promise,['a','b'],first);
  const executed=[];
  await app.perform(()=>executed.push('overlap'),['b']);
  await app.perform(()=>executed.push('global write'),'write');
  await app.perform(()=>executed.push('different account'),['c'],other);
  await app.perform(()=>executed.push('read'),'read');
  assert.deepEqual(executed,['different account','read']);
  assert.match(app.elements.get('toasts').textContent,/đang được xử lý/);
  assert.equal(first.getAttribute('aria-busy'),'true');
  held.resolve();await active;
  await app.perform(()=>executed.push('retried'),['b']);
  assert.equal(executed.at(-1),'retried');
});

test('logout clears all session data and rejects late HTTP/socket work',async()=>{
  const staleWorld=pending(), staleTicket=pending();let ticketCount=0, oldSignal;
  const app=await dashboard((url,options)=>{
    if(url.startsWith('/api/world')){oldSignal=options.signal;return staleWorld.promise;}
    if(url==='/api/ws-ticket'&&++ticketCount===2)return staleTicket.promise;
  });
  await app.connectSocket();const oldSocket=app.sockets[0];
  const oldMessage=oldSocket.onmessage,oldClose=oldSocket.onclose, heldSocket=app.connectSocket();
  assert.equal(oldSocket.closed,1);
  const heldWorld=assert.rejects(app.loadWorld(),{name:'AbortError'});
  const confirmation=app.confirmDialog('Private','Private');
  const views=['trade','bootstrap','sanboss','sannoel','sanvankhi','trichxuat','farmquai','rongthan'];
  for(const view of views)app.elements.get(`${view}-view`).textContent='Private';
  Object.assign(app.S,{meta:[{}],accounts:[{}],trade:{},bootstrap:{},selected:'one',sanBossDomAcc:'one',txDomAcc:'one',fqDomAcc:'one',rtDomAcc:'one',token:'old'});
  app.storage.set('nro_session_token','old');
  app.showLogin();
  assert.equal(oldSignal.aborted,true);
  assert.equal(await confirmation,false);
  assert.equal(app.elements.get('dialog-content').textContent,'');
  for(const view of views)assert.equal(app.elements.get(`${view}-view`).textContent,'');
  for(const key of ['trade','bootstrap','selected','sanBossDomAcc','txDomAcc','fqDomAcc','rtDomAcc'])assert.equal(app.S[key],null);
  assert.equal(app.S.meta.length,0);assert.equal(app.S.accounts.length,0);
  assert.equal(app.storage.has('nro_session_token'),false);
  app.S.loggedIn=true; // Simulate a subsequent authenticated session.
  staleWorld.resolve(reply({...world,accounts:[{id:'stale'}]}));staleTicket.resolve(reply({ticket:'old'}));
  await heldWorld;await heldSocket;
  oldMessage({data:JSON.stringify({...world,accounts:[{id:'old socket'}]})});oldClose();
  assert.equal(app.S.accounts.length,0);assert.equal(app.sockets.length,1);
  assert.equal(app.timers.size,0);
});

test('a 401 clears the current session but a stale 401 cannot clear a later session',async()=>{
  const late=pending();
  const app=await dashboard(url=>url==='/api/late'?late.promise:url==='/api/401'?Promise.resolve(reply({},401)):undefined);
  const old=assert.rejects(app.api('late'),{name:'AbortError'});
  await assert.rejects(app.api('401'),/401/);
  assert.equal(app.S.loggedIn,false);
  assert.match(app.elements.get('login-error').textContent,/hết/);
  app.S.loggedIn=true;
  late.resolve(reply({},401));await old;
  assert.equal(app.S.loggedIn,true);
});

test('bag revision updates quantity and box contents without slot-count changes',async()=>{
  const app=await dashboard();
  app.S.tab='bag';
  const bag=(rev,quantity,boxQuantity)=>({account_id:'a',bag_view_seq:rev,bag:{slots:[{template_id:101,quantity},null],box_slots:[{template_id:202,quantity:boxQuantity}]}});
  app.S.detail=bag(1,3,4);app.renderDetail();
  const panel=app.elements.get('detail-content'),first=panel.children[0];
  assert.match(panel.textContent,/#1013/);
  app.renderDetail();assert.equal(panel.children[0],first);
  app.S.detail=bag(2,7,9);app.renderDetail();
  assert.notEqual(panel.children[0],first);
  assert.match(panel.textContent,/#1017/);assert.match(panel.textContent,/#2029/);
});

test('toasts coalesce duplicate errors and keep at most five items and timers',async()=>{
  const app=await dashboard(), container=app.elements.get('toasts');
  app.toast('Lỗi',true);app.toast('Lỗi',true);
  assert.equal(container.children.length,1);assert.match(container.textContent,/×2/);
  for(let n=0;n<10;n++)app.toast(`Notice ${n}`);
  assert.equal(container.children.length,5);assert.equal(app.timers.size,5);
  assert.doesNotMatch(container.textContent,/Lỗi/);
});

test('clicking sannoel and sanvankhi sidebar buttons opens and renders each view',async()=>{
  const app=await dashboard();
  const checkOnlyVisible=activeId=>{
    for(const id of ['dashboard-view','trade-view','bootstrap-view','sanboss-view','sannoel-view','sanvankhi-view','trichxuat-view','farmquai-view','rongthan-view']){
      assert.equal(app.elements.get(id).hidden,id!==activeId,`${id} hidden state when ${activeId} active`);
    }
  };

  // Empty state (no accounts)
  await app.navButtons.get('sannoel').emit('click');
  assert.equal(app.S.nav,'sannoel');
  checkOnlyVisible('sannoel-view');
  assert.match(app.elements.get('sannoel-view').textContent,/Auto Săn Quà Noel/);

  await app.navButtons.get('sanvankhi').emit('click');
  assert.equal(app.S.nav,'sanvankhi');
  checkOnlyVisible('sanvankhi-view');
  assert.match(app.elements.get('sanvankhi-view').textContent,/Auto Săn Vận Khí/);

  // Populated state with account detail (even with empty partial defaults)
  app.S.defaults={auto_san_boss:{},auto_san_qua_noel:{},auto_san_van_khi:{}};
  app.S.accounts=[{id:'a1',name:'Acc1',username:'u1',online:true,san_boss_killed:0}];
  app.S.selected='a1';
  app.S.detail={
    account_id:'a1',username:'u1',char_name:'Hero',server:'S1',connection:'Online',
    hp:100,mp:100,map_name:'Đảo Kamê',zone_id:1,auto_status:'Idle',
    settings:{auto_san_boss:{},auto_san_qua_noel:{},auto_san_van_khi:{}},
    boss_list_normal:[],boss_list_vip:[],skills:[],logs:[],bag:{slots:[]},
  };

  await app.navButtons.get('sannoel').emit('click');
  assert.equal(app.S.nav,'sannoel');
  checkOnlyVisible('sannoel-view');
  assert.match(app.elements.get('sannoel-view').textContent,/Lọc quà Noel ưu tiên nhặt/);
  assert.match(app.elements.get('sannoel-view').textContent,/Cấu hình Auto Săn Quà Noel/);
  assert.match(app.elements.get('sannoel-view').textContent,/Dò lại khu \(Spam máy dò\) & Đa tài khoản/);

  // Quá dame (giây) MUST remain editable even when fight_until_boss_dead is true
  app.S.detail.settings.auto_san_qua_noel={fight_until_boss_dead:true,boss_damage_timeout_sec:5};
  app.S.draft=null;
  await app.navButtons.get('sannoel').emit('click');
  const findById=(node,targetId)=>{
    if(node?.id===targetId||node?.getAttribute?.('id')===targetId)return node;
    for(const c of node?.children||[]){const f=findById(c,targetId);if(f)return f;}
    return null;
  };
  const noelTimeout=findById(app.elements.get('sannoel-view'),'sn-damage-timeout');
  assert.ok(noelTimeout,'sn-damage-timeout should exist');
  assert.equal(Boolean(noelTimeout.disabled),false,'Quá dame input must not be disabled');

  await app.navButtons.get('sanboss').emit('click');
  assert.equal(app.S.nav,'sanboss');
  checkOnlyVisible('sanboss-view');
  assert.match(app.elements.get('sanboss-view').textContent,/Dò lại khu \(Spam máy dò\) & Đa tài khoản/);
  assert.ok(findById(app.elements.get('sanboss-view'),'sb-reroll-delay'));

  await app.navButtons.get('sanvankhi').emit('click');
  assert.equal(app.S.nav,'sanvankhi');
  checkOnlyVisible('sanvankhi-view');
  assert.match(app.elements.get('sanvankhi-view').textContent,/Chỉ tele theo \(không gây dame\)/);
  assert.match(app.elements.get('sanvankhi-view').textContent,/Cấu hình Auto Săn Vận Khí/);
  assert.match(app.elements.get('sanvankhi-view').textContent,/Dò lại khu \(Spam máy dò\) & Đa tài khoản/);
  assert.ok(findById(app.elements.get('sanvankhi-view'),'svk-reroll-delay'));
  assert.ok(findById(app.elements.get('sanvankhi-view'),'svk-multi-role'));
});
