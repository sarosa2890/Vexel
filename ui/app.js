'use strict'
const $=id=>document.getElementById(id)
const icon=name=>'<i data-lucide="'+name+'"></i>'
const draw=()=>{
 // Do not re-create already rendered SVGs on every tab title update.
 if(document.querySelector('i[data-lucide]')){
  for(const el of document.querySelectorAll('i[data-lucide]')){
   const name=el.dataset.lucide
   const key=name.split('-').map(x=>x[0].toUpperCase()+x.slice(1)).join('')
   if(!lucide.icons[key])continue
   const svg=lucide.createElement(lucide.icons[key])
   svg.dataset.lucide=name
   el.replaceWith(svg)
  }
 }
}
const post=(cmd,extra={})=>window.ipc?.postMessage(JSON.stringify({cmd,...extra}))
const click=(id,fn)=>$(id).onclick=fn
const engines={'DuckDuckGo':'duckduckgo.png','Google':'google.png','Brave Search':'brave.svg','Startpage':'startpage.ico'}
const models={'Google AI':'gemini.svg',ChatGPT:'openai.svg',Perplexity:'perplexity.svg',Claude:'claude.svg'}
function providerIcon(file){
 const img=document.createElement('img')
 img.className='providerLogo'
 img.src='assets/providers/'+file
 img.alt=''
 img.draggable=false
 return img
}
let engine=Object.hasOwn(engines,localStorage.engine)?localStorage.engine:'DuckDuckGo'
let model=Object.hasOwn(models,localStorage.model)?localStorage.model:'ChatGPT'
let ai=false,active=1,seq=1,tabs=[{id:1}],timer
let torMode=false,ready=false,offline=false
const spaces=[{tabs,active},{tabs:[{id:++seq}],active:seq}]
let addons=[],installing=false,offer=null
let popupId=null
let pins=[]
try{
 const stored=JSON.parse(localStorage.getItem('pins')||'[]')
 if(Array.isArray(stored))pins=stored.filter(id=>typeof id==='string')
}catch{}
const current=()=>tabs.find(t=>t.id===active)
function toast(msg){
 clearTimeout(timer);$('toast').hidden=false;$('toast').textContent=msg
 timer=setTimeout(()=>$('toast').hidden=true,4200)
}
function render(){
 const pool=new Map([...$('tabs').children].map(el=>[+el.dataset.id,el]))
 for(const [index,t] of tabs.entries()){
  let b=pool.get(t.id)
  if(!b){
   b=document.createElement('button')
   b.dataset.id=t.id
   b.innerHTML=icon(t.url?'globe':'square-dashed')+'<span></span>'+icon('x')
   wireTab(b,t)
   $('tabs').append(b)
  }
  pool.delete(t.id)
  b.className='tab'+(active===t.id?' selected':'')+(t.loading?' loading':'')
  b.classList.toggle('pinned',!!t.pinned)
  b.classList.toggle('sleeping',!!t.asleep)
  b.title=t.title||t.url||'Новая вкладка'
  b.setAttribute('aria-label',b.title)
  b.setAttribute('aria-pressed',String(t.id===active))
  if($('tabs').children[index]!==b)$('tabs').insertBefore(b,$('tabs').children[index]||null)
  const symbol=t.discarded?'cloud-off':t.asleep?'moon':t.pinned?'pin':t.url?'globe':'square-dashed'
  if(b.firstChild.dataset.lucide!==symbol)b.firstChild.outerHTML=icon(symbol)
  b.querySelector('span').textContent=t.pinned?Array.from(b.title)[0].toLocaleUpperCase():b.title
 }
 for(const el of pool.values())el.remove()
 if(updateState==='ready'&&$('autoUpdate').checked)try{rememberTabs()}catch{}
 installButton();markStar()
 draw();document.querySelector('.selected')?.scrollIntoView({block:'nearest',inline:'nearest'})
 scene()
}
function select(id){
 const next=tabs.find(t=>t.id===id)
 selectedTab(next)
 const reload=next.discarded
 if(reload){next.discarded=false;next.asleep=false;next.loading=true}
 active=id;post('select',{id});scheduleSleep();$('url').value=current().url||'';render()
 if(reload){closePanels();go(next.url,'DuckDuckGo')}
 if(!current().url)$('query').focus()
}
function add(){tabs.push({id:++seq});select(seq)}
function network(s={}){
 ready=torMode&&!!s.ready
 offline=torMode&&!!s.offline
 const btn=$('network')
 btn.setAttribute('aria-checked',String(torMode))
 btn.title=torMode?'Выключить TorNET и возобновить обычные вкладки':'Включить TorNET и заморозить обычные вкладки'
 btn.classList.toggle('live',ready)
 btn.classList.toggle('connecting',torMode&&!ready&&!offline)
 $('state').textContent=!torMode?'Выкл':ready?(s.bridge?'Через мост':'Вкл'):offline?'Нет связи':(s.progress||0)+'%'
 $('country').hidden=!ready||!s.country||s.country==='—'
 $('country').textContent=s.country||''
 $('save').textContent=torMode?'Сохранить и переподключиться':'Сохранить мосты'
 $('rotate').hidden=!ready
 $('renew').disabled=!ready
 installButton()
 if(s.new)toast('Запрошена новая цепочка')
 scene()
}
function switchNetwork(notify=true){
 spaces[+torMode]={tabs,active,query:$('query').value,draft:$('url').value}
 torMode=!torMode
 const dest=spaces[+torMode]
 tabs=dest.tabs;active=dest.active
 $('url').value=dest.draft??current().url??''
 $('query').value=dest.query||''
 if(notify)post('switch',{arg:torMode,id:active})
 jobs=[];syncDownloads();post('downloads')
 network();render();renderAddons();scheduleSleep();scheduleUpdate();updateButtons()
 if(!current().url)$('query').focus()
}
function modes(){
 $('engine').innerHTML=icon('chevron-down')
 $('engine').prepend(providerIcon(engines[engine]),engine)
 $('engine').setAttribute('aria-label','Поисковая система · '+engine)
 $('ai').firstElementChild.remove()
 if(ai)$('ai').prepend(providerIcon(models[model]))
 else $('ai').insertAdjacentHTML('afterbegin',icon('sparkles'))
 $('ai').setAttribute('aria-label',ai?'Режим ИИ · '+model:'Включить режим ИИ')
 $('ai').classList.toggle('on',ai)
 $('ai').querySelector('span').textContent=ai?model:'ИИ'
 $('query').placeholder=ai?'Спросить '+model:'Поиск в интернете или адрес сайта'
 $('url').placeholder=ai?'Запрос для '+model:'Поиск или адрес сайта'
 draw()
}
function closePanels(){
 document.querySelectorAll('.open').forEach(el=>el.classList.remove('open'))
 post('overlay',{arg:false})
}
function panel(id){
 document.querySelectorAll('.open').forEach(el=>el.classList.remove('open'));$('shade').classList.add('open');$(id).classList.add('open')
 post('overlay',{arg:true})
}
function menu(isAI){
 const m=$('menu');m.innerHTML='<small>'+(isAI?'МОДЕЛЬ ИИ':'ПОИСКОВАЯ СИСТЕМА')+'</small>'
 for(const [name,symbol] of Object.entries(isAI?models:engines)){
  const b=document.createElement('button');b.append(providerIcon(symbol),name)
  if(name===(isAI?model:engine))b.className='on'
  b.onclick=()=>{if(isAI)model=localStorage.model=name;else engine=localStorage.engine=name
   ai=isAI;closePanels();modes();$('url').focus();$('url').select()}
  m.append(b)
 }
 panel('menu');draw()
}
function go(arg,mode=ai?model:engine){post('go',{id:active,arg,mode,protected:torMode})}
for(const [form,input] of [['bar','url'],['search','query']]){
 $(form).onsubmit=e=>{e.preventDefault();go($(input).value)}
}
click('plus',add);click('shade',closePanels)
document.querySelectorAll('.close').forEach(b=>b.onclick=closePanels)
click('network',()=>switchNetwork())
for(const id of ['settings','bridges'])click(id,()=>panel('tor'))
for(const id of ['back','forward','reload','folder','crx'])click(id,()=>post(id))
function installButton(){
 const btn=$('install')
 btn.hidden=!current().store || (torMode&&!ready)
 btn.disabled=installing
 btn.textContent=installing?'Загрузка…':addons.some(x=>x.id===current().store)?'Установлено':'Установить в Vexel'
}
function openExtensions(){
 $('sources').hidden=true
 $('offer').hidden=true
 panel('extensions');post('manager')
}
click('ext',openExtensions)
click('closePopup',()=>post('dismiss_popup'))
document.addEventListener('pointerdown',e=>{
 if(popupId&&!e.target.closest('#pins button,#closePopup'))post('dismiss_popup')
},true)
function markPopup(){
 $('closePopup').hidden=!popupId
 for(const button of $('pins').children){
  button.setAttribute('aria-expanded',String(button.dataset.id===popupId))
 }
}
click('import',()=>{$('sources').hidden=!$('sources').hidden;if(!$('sources').hidden)$('storeURL').focus()})
click('catalog',()=>{closePanels();if(current().url)add();go('https://chromewebstore.google.com/','DuckDuckGo')})
$('fromLink').onsubmit=e=>{e.preventDefault();post('store_link',{arg:$('storeURL').value})}
click('accept',()=>{
 if(offer && current().store===offer)post('store')
 else toast('Карточка изменилась. Выберите расширение снова.')
})
function extIcon(item){
 if(item.icon){
  const img=document.createElement('img');img.src=item.icon;img.alt=''
  return img
 }
 const el=document.createElement('i');el.dataset.lucide='puzzle'
 return el
}
function options(item){
 closePanels();add();post('go',{id:active,protected:torMode,options:item.id})
}
function openAction(item){
 if(!item.on||item.error||(torMode&&!item.torAllowed))return openExtensions()
 if(item.popup){closePanels();post('popup',{arg:item.id})}
 else if(item.settings)options(item)
 else{openExtensions();toast('Расширение не объявляет меню. Доступно управление через ⋮')}
}
function renderAddons(){
 installButton()
 $('items').replaceChildren()
 $('pins').replaceChildren()
 $('lite').hidden=addons.some(i=>i.id==='ddkjiahejlhfcafbddmgiahcphecmpfh')
 for(const id of pins){
  const item=addons.find(x=>x.id===id&&x.on&&!x.error&&(!torMode||x.torAllowed))
  if(!item)continue
  const b=document.createElement('button');b.title=item.name;b.append(extIcon(item))
  b.dataset.id=id
  b.onclick=()=>openAction(item)
  b.oncontextmenu=e=>{e.preventDefault();openExtensions()}
  $('pins').append(b)
 }
 markPopup()
 if(!addons.length){
  const p=document.createElement('p');p.className='empty'
  p.textContent='Здесь появятся установленные расширения.'
  $('items').append(p)
 }
 for(const item of addons){
  const pinned=pins.includes(item.id)
  const el=document.createElement('div');el.className='addon'
  const row=document.createElement('div');row.className='addonRow'
  const main=document.createElement('button');main.className='openAddon'
  main.append(extIcon(item));main.title=item.name
  const caption=document.createElement('span');caption.textContent=item.name
  const sub=document.createElement('small')
  sub.textContent=item.error?'Ошибка загрузки':!item.on?'Отключено':torMode&&!item.torAllowed?'Нет доступа к TorNET':item.popup?'Открыть меню':item.settings?'Открыть настройки':'Без всплывающего меню'
  main.append(caption);caption.append(sub)
  const pin=document.createElement('button')
  pin.title=pinned?'Открепить':'Закрепить на панели';pin.classList.toggle('on',pinned)
  pin.innerHTML=icon(pinned?'pin-off':'pin')
  pin.onclick=()=>{
   pins=pinned?pins.filter(x=>x!==item.id):[...pins,item.id]
   localStorage.setItem('pins',JSON.stringify(pins));renderAddons()
  }
  const more=document.createElement('button');more.innerHTML=icon('ellipsis-vertical');more.title='Управление'
  const box=document.createElement('div');box.className='addonDetails';box.hidden=true
  more.onclick=()=>{box.hidden=!box.hidden}
  main.onclick=()=>item.on&&!item.error&&(!torMode||item.torAllowed)&&(item.popup||item.settings)?openAction(item):more.click()
  row.append(main,pin,more)
  const info=document.createElement('p')
  info.textContent=item.error||[item.version,torMode&&item.on&&!item.torAllowed?'Нет доступа к TorNET':item.loaded?'Работает':item.on?'Ожидает проверки':'Отключено'].filter(Boolean).join(' · ')
  box.append(info)
  const action=(title,fn)=>{
   const b=document.createElement('button');b.textContent=title;b.onclick=fn;box.append(b)
  }
  if(item.on&&!item.error)action(item.torAllowed?'Запретить в TorNET':'Разрешить в TorNET',()=>post('tor_access',{arg:item.id,allow:!item.torAllowed}))
  if(item.settings&&item.on&&!item.error&&(!torMode||item.torAllowed))action('Настройки',()=>options(item))
  action(item.on?'Отключить':'Включить',()=>post('toggle',{arg:item.id}))
  action('Удалить',()=>{if(confirm('Удалить расширение '+item.name+'?'))post('delete',{arg:item.id})})
  el.append(row,box);$('items').append(el)
 }
 draw()
}
click('lite',()=>post('lite'))
click('engine',()=>menu(false))
click('ai',()=>{ai=!ai;modes();$('url').focus();$('url').select()})
$('ai').oncontextmenu=e=>{e.preventDefault();menu(true)}
click('ask',()=>{ai=true;modes();$('query').focus()})
click('shop',()=>go('https://chromewebstore.google.com/','DuckDuckGo'))
$('install').title='Установить расширение'
click('install',()=>addons.some(i=>i.id===current().store)?openExtensions():post('store'))
click('save',()=>post('save',{config:{enabled:$('enabled').checked,list:$('list').value}}))
for(const id of ['rotate','renew'])click(id,()=>{
 $('rotate').classList.add('spin');$('state').textContent='Смена цепи';post('new')
 setTimeout(()=>$('rotate').classList.remove('spin'),1800)
})
document.addEventListener('keydown',e=>{
 if(e.key==='Escape'){post('dismiss_popup');closePanels()}

})
window.receive=v=>{
 if(v.version)setupUpdates(v)
 if(v.update)updateInfo(v.update)
 if(v.discarded||v.napState||v.metrics||"battery" in v)performanceMessage(v)
 if(v.shortcut)shortcut(v.shortcut)
 if(v.downloads&&v.tor===torMode){
  jobs=v.downloads;syncDownloads()
  if(v.started)toast('Загрузка началась · Ctrl+J')
 }
 if('popup' in v){popupId=v.popup;markPopup()}
 if(v.note||v.error)toast(v.note||v.error)
 if(v.presets)for(const id of ['obfs4','snowflake'])click(id,()=>{$('enabled').checked=true;$('list').value=v.presets[id]})
 if(v.config){$('enabled').checked=v.config.enabled;$('list').value=v.config.list}
 if(v.switchRejected)switchNetwork(false)
 if(v.status)network(v.status)
 if(v.cmd==='page'){
  const t=tabs.find(x=>x.id===v.id)||spaces[+!torMode].tabs.find(x=>x.id===v.id)
  if(!t||t.discarded)return
  const previous=t.url
  if(v.url==='about:blank'&&v.loading===false)v={...v,url:'',title:''}
  Object.assign(t,v)
  recordVisit(t,v,previous,tabs.includes(t)?torMode:!torMode)
  if(!tabs.includes(t))return
  if(typeof v.url==='string'&&updateState==='ready'&&$('autoUpdate').checked)try{rememberTabs()}catch{}
  if(t===current()&&typeof v.url==='string'){
   $('query').value=''
   if(v.loading||document.activeElement!==$('url'))$('url').value=v.url
  }
  if(v.title!==undefined&&!v.url){
   const el=$('tabs').querySelector('[data-id="'+t.id+'"]')
   if(el){
    el.title=t.title||t.url||'Новая вкладка'
    el.setAttribute('aria-label',el.title)
    el.querySelector('span').textContent=t.pinned?Array.from(el.title)[0].toLocaleUpperCase():el.title
   }
  }else{
   if(v.loading===false&&t.id!==active)t.idleSince=Date.now()
   render();scheduleSleep()
  }
 }
 if(v.items){
  if(localStorage.getItem('pins')===null){
   pins=v.items.filter(i=>i.on&&i.popup).map(i=>i.id)
  }
  if(v.added){
   for(const item of v.items)if(item.popup&&item.loaded&&!addons.some(x=>x.id===item.id)&&!pins.includes(item.id))pins.push(item.id)
   $('sources').hidden=true;$('offer').hidden=true;$('storeURL').value=''
  }
  addons=v.items
  pins=pins.filter(id=>addons.some(x=>x.id===id))
  try{localStorage.setItem('pins',JSON.stringify(pins))}catch{toast('Не удалось сохранить закреплённые расширения')}
  renderAddons()
 }
 if(v.offer){
  current().store=v.offer;offer=v.offer;openExtensions()
  if(!addons.some(i=>i.id===offer)){
   $('offerName').textContent=current().title||offer
   $('offer').hidden=false
  }
  installButton()
 }
 if(v.openLink){add();go(v.openLink,'DuckDuckGo')}
 if(typeof v.installing==='boolean'){
  installing=v.installing
  $('downloading').hidden=!installing
  for(const id of ['accept','lite','crx','folder'])$(id).disabled=installing
  installButton()
 }
}
const canvas=document.querySelector('canvas'),g=canvas.getContext('2d')
const reduced=matchMedia('(prefers-reduced-motion: reduce)')
let clockTimer
let frame=0,last=0,phase=0
// The mesh changes only on resize. Per frame only the three wave phases move.
let waves=[]
function prepareWaves(target){
 const {width:w,height:h}=target,n=Math.min(300,Math.max(1,Math.ceil(w/5)))
 return Array.from({length:36},(_,i)=>{
  const t=i/35,points=new Float32Array((n+1)*8)
  for(let j=0;j<=n;j++){
   const u=j/n,edge=(2*u-1)**2,a=19*u+3*t,b=32*u-4*t,c=14*u+4*t
   points.set([u*w,h*(.81+.22*t-.28*edge),-.10*h*edge*Math.sin(a),-.10*h*edge*Math.cos(a),
    -.065*h*edge*Math.cos(b),-.065*h*edge*Math.sin(b),.04*h*Math.sin(c),.04*h*Math.cos(c)],j*8)
  }
  return {points,opacity:.065+.19*(1-t)}
 })
}
function landscape(){
 if(landscapes[look.paper])return glints(g,look.paper,phase*2)
 if(look.paper!=='waves')return
 drawWaves(g,waves,phase,waveColor)
}
function drawWaves(g,waves,phase,waveColor){
 const {width:w,height:h}=g.canvas
 const a=Math.cos(phase),b=Math.sin(phase),c=Math.cos(phase*.7),d=Math.sin(phase*.7),e=Math.cos(phase*.85),f=Math.sin(phase*.85)
 g.clearRect(0,0,w,h);g.lineWidth=.85
 for(const {points:p,opacity} of waves){
  g.beginPath()
  for(let j=0;j<p.length;j+=8)g.lineTo(p[j],p[j+1]+p[j+2]*a+p[j+3]*b+p[j+4]*c+p[j+5]*d+p[j+6]*e+p[j+7]*f)
  g.globalAlpha=opacity;g.strokeStyle=waveColor;g.stroke()
 }
}
let waveColor
function animate(now){
 if(now-last>=1000/30-1){
  phase+=Math.min(80,now-last)*.00048;last=now;landscape()
 }
 frame=requestAnimationFrame(animate)
}
function scene(){
 tickClock()
 document.body.classList.toggle("saving",saving())
 const home=!current().url
 document.querySelector('main').classList.toggle('away',!home)
 $('paused').hidden=home||!torMode||ready
 $('paused').lastElementChild.textContent=offline?'TorNET недоступен. Проверьте настройки мостов.':'Вкладка ждёт подключения TorNET'
 const preview=$('appearance').classList.contains('open')
 const blocked=saving()||reduced.matches
 $('motionHint').hidden=!blocked||!look.motion||look.paper==='plain'
 const moving=look.motion&&!blocked&&!document.hidden&&(preview||(home&&!$('shade').classList.contains('open')))
 still.classList.toggle('drift',moving&&look.paper==='own')
 const run=moving&&(look.paper==='waves'||!!landscapes[look.paper])
 if(home&&saving()&&frame)landscape()
 if(!run&&frame){cancelAnimationFrame(frame);frame=0}
 if(run&&!frame){last=performance.now();frame=requestAnimationFrame(animate)}
}
function size(){
 const scale=Math.min(1,1920/Math.max(1,canvas.clientWidth),1200/Math.max(1,canvas.clientHeight))
 canvas.width=Math.round(canvas.clientWidth*scale);canvas.height=Math.round(canvas.clientHeight*scale)
 const key=[look.paper,canvas.width,canvas.height].join('/')
 if(still.dataset.cache!==key){
  still.dataset.cache=key
  still.width=landscapes[look.paper]?canvas.width:1
  still.height=landscapes[look.paper]?canvas.height:1
  paintStill(still.getContext('2d'),look.paper)
 }
 if(look.paper==='waves'){
  waveColor=getComputedStyle(document.documentElement).getPropertyValue('--a')
  waves=prepareWaves(canvas)
 }
 landscape()
}
window.onresize=size
document.addEventListener('visibilitychange',scene)
reduced.addEventListener('change',scene)
new MutationObserver(scene).observe($('shade'),{attributes:true,attributeFilter:['class']})
setupLibrary();initAppearance();initPerformance();modes();render();post('init')
function clock(){
 const now=new Date()
 $('time').textContent=now.toLocaleTimeString('ru-RU',{hour:'2-digit',minute:'2-digit',second:look.seconds?'2-digit':undefined})
 $('date').textContent=now.toLocaleDateString('ru-RU',{weekday:'short',day:'numeric',month:'long'})
}
function tickClock(){
 clearTimeout(clockTimer)
 if(look.showClock&&!document.hidden&&(!current().url||$('appearance').classList.contains('open'))){
  clock()
  const step=look.seconds?1000:60000
  clockTimer=setTimeout(tickClock,step-Date.now()%step+10)
 }
}
tickClock()
