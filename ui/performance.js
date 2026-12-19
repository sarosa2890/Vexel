'use strict'
const savedDelay=Number(localStorage.getItem('sleepDelay')??5)
let sleepDelay=([0,1,5,15,30,60].includes(savedDelay)?savedDelay:5)*60000
let sleepTimer,napToken=0,taskTimer,prevSample,stats,battery=false
let economy=localStorage.getItem('economy')||'auto'
const saving=()=>economy==='on'||(economy==='auto'&&battery)
const tasksOpen=()=>$('tasks').classList.contains('open')
const canSleep=t=>t.id!==active&&!t.loading&&!t.asleep&&!t.sleepPending&&!!safeAddress(t.url)
function nap(t){
 if(!canSleep(t))return
 t.sleepPending=Date.now();t.blocked=''
 post('nap',{id:t.id,tor:torMode,token:++napToken})
}
function discardTabs(list){
 const candidates=list.filter(t=>t.asleep&&!t.discarded&&t.id!==active)
 if(!candidates.length)return
 if(confirm('Выгрузить вкладки из памяти ('+candidates.length+')? При открытии сайты загрузятся заново. Несохранённые данные и история переходов внутри вкладки будут потеряны.')){
  for(const t of candidates)post('discard',{id:t.id,tor:torMode})
 }
}
function wake(t){
 if(t.discarded){closePanels();select(t.id);return}
 t.idleSince=Date.now();t.blocked=''
 post('wake',{id:t.id,tor:torMode})
}
function keepAwake(t){
 t.keep=!t.keep
 if(!t.discarded&&t.keep&&(t.asleep||t.sleepPending))wake(t)
 t.idleSince=Date.now()
 scheduleSleep();drawTasks()
}
function scheduleSleep(){
 clearTimeout(sleepTimer)
 if(!sleepDelay)return
 const now=Date.now()
 let next=Infinity
 for(const t of tabs){
  if(t.id===active||t.pinned||t.keep||t.asleep||t.loading||!safeAddress(t.url))continue
  t.idleSince??=now
  if(t.sleepPending&&now-t.sleepPending>15000)wake(t)
  if(!t.sleepPending&&now-t.idleSince>=sleepDelay)nap(t)
  next=Math.min(next,t.sleepPending?t.sleepPending+16000:t.idleSince+sleepDelay)
 }
 if(Number.isFinite(next))sleepTimer=setTimeout(scheduleSleep,Math.max(100,next-now))
}
function selectedTab(t){
 if(t.id!==active){
  if(current())current().idleSince=Date.now()
  t.idleSince=null;t.blocked=''
 }
}
let repaintPending=false
function repaintTasks(){
 if(repaintPending)return
 repaintPending=true
 setTimeout(()=>{repaintPending=false;render();scheduleSleep();drawTasks()},32)
}
function performanceMessage(v){
 if('battery' in v&&battery!==v.battery){battery=v.battery;scene();drawTasks()}
 if(v.discarded){
  const t=tabs.find(t=>t.id===v.discarded)||spaces[+!torMode].tabs.find(t=>t.id===v.discarded)
  if(t){
   t.discarded=true;t.asleep=true;t.sleepPending=0
   if(stats)delete stats.ids[t.id]
   if(tabs.includes(t)){if(t.id===active)select(t.id);else repaintTasks()}
  }
 }
 if(v.napState){
  const t=tabs.find(x=>x.id===v.napState)||spaces[+!torMode].tabs.find(x=>x.id===v.napState)
  if(!t)return
  t.asleep=v.asleep;t.sleepPending=0;t.blocked=v.reason||''
  if(!t.asleep)t.idleSince=Date.now()
  if(tabs.includes(t))repaintTasks()
 }
 if(v.metrics&&v.metrics.tor===torMode&&tasksOpen()){
  const m=v.metrics,now=performance.now(),procs=new Map()
  let ram=0,cpu=0
  for(const p of m.processes){
   const old=prevSample?.procs.get(p.pid)
   p.cpu=old?Math.max(0,p.ms-old.ms)*100/Math.max(1,now-prevSample.time)/m.cores:null
   procs.set(p.pid,p);ram+=p.ram;cpu+=p.cpu||0
  }
  stats={ram,cpu:prevSample?cpu:null,procs,ids:m.ids}
  prevSample={time:now,procs}
  drawTasks()
 }
}
const taskIcons={sleep:'moon',wake:'sun',close:'x',keep:'shield'}
function showTasks(){
 panel('tasks')
 stats=prevSample=null
 $('delay').value=String(sleepDelay/60000)
 $('energy').value=economy
 drawTasks()
 post('tasks')
 clearInterval(taskTimer)
 taskTimer=setInterval(()=>{if(tasksOpen())post('tasks');else stopTasks()},2000)
}
function stopTasks(){clearInterval(taskTimer);stats=prevSample=null}
function taskState(t){
 if(t.id===active)return 'Активна'
 if(t.discarded)return 'Выгружена'
 if(t.asleep)return 'Спит'
 if(t.sleepPending)return 'Приостановка…'
 if(t.loading)return 'Загрузка…'
 if(!safeAddress(t.url))return 'Служебная'
 if(t.keep||t.pinned)return 'Без автосна'
 return t.blocked||'В фоне'
}
const cpuText=value=>value==null?'—':value.toFixed(1)+'%'
function drawTasks(){
 if(!tasksOpen())return
 $('totalRam').textContent=stats?bytes(stats.ram):'—'
 $('totalCpu').textContent=cpuText(stats?.cpu)
 $('sleepCount').textContent=tabs.filter(t=>t.asleep).length+' / '+tabs.length
 $('powerState').textContent=saving()?'Экономия включена':'Обычный режим'
 $('discardAll').disabled=!tabs.some(t=>t.asleep&&!t.discarded&&!t.keep&&!t.pinned)
 $('napAll').disabled=!tabs.some(t=>canSleep(t)&&!t.pinned&&!t.keep)
 const list=$('taskRows'),pool=new Map([...list.children].map(el=>[+el.dataset.id,el]))
 const counts={}
 for(const pid of Object.values(stats?.ids||{}))counts[pid]=(counts[pid]||0)+1
 for(const t of tabs){
  let row=pool.get(t.id)
  if(!row){
   row=document.createElement('div');row.className='task';row.dataset.id=t.id
   const name=control(row,'Перейти к вкладке',()=>{closePanels();select(t.id)})
   name.innerHTML='<strong></strong><span></span>'
   row.append(document.createElement('span'),document.createElement('span'))
   control(row,'Не усыплять автоматически',()=>keepAwake(t),taskIcons.keep)
   control(row,'Усыпить',()=>{if(t.asleep)wake(t);else nap(t);drawTasks()},taskIcons.sleep)
   control(row,'Закрыть вкладку',()=>{closeTab(t);drawTasks()},taskIcons.close)
   list.append(row)
  }
  pool.delete(t.id)
  const [name,mem,usage,keep,sleep]=row.children
  const pid=stats?.ids[t.id],proc=stats?.procs.get(pid),shared=counts[pid]>1
  name.title=t.title||t.url||'Новая вкладка'
  name.firstChild.textContent=name.title
  name.lastChild.textContent=taskState(t)+(pid?' · PID '+pid:'')+(shared?' · общий':'')
  name.classList.toggle('on',t.id===active)
  mem.textContent=proc?bytes(proc.ram):'—';usage.textContent=cpuText(proc?.cpu)
  keep.disabled=!!t.pinned||!safeAddress(t.url)
  keep.classList.toggle('on',!!t.keep||!!t.pinned)
  keep.title=t.pinned?'Закреплена':t.keep?'Разрешить автосон':'Не усыплять автоматически'
  keep.setAttribute('aria-label',keep.title)
  sleep.disabled=!t.asleep&&!canSleep(t)
  sleep.title=t.discarded?'Загрузить заново':t.asleep?'Разбудить':'Усыпить'
  sleep.setAttribute('aria-label',sleep.title)
  const symbol=t.asleep?'sun':'moon'
  if(sleep.firstChild.dataset.lucide!==symbol)sleep.innerHTML=icon(symbol)
 }
 for(const row of pool.values())row.remove()
 draw()
}
function initPerformance(){
 click('taskButton',showTasks)
 click('discardAll',()=>discardTabs(tabs.filter(t=>!t.keep&&!t.pinned)))
 click('napAll',()=>{for(const t of tabs)if(!t.keep&&!t.pinned)nap(t);drawTasks()})
 $('delay').onchange=()=>{
  sleepDelay=Number($('delay').value)*60000;localStorage.sleepDelay=$('delay').value
  scheduleSleep()
 }
 $('energy').onchange=()=>{economy=localStorage.economy=$('energy').value;scene();drawTasks()}
 new MutationObserver(()=>{if(!tasksOpen())stopTasks()}).observe($('tasks'),{attributes:true,attributeFilter:['class']})
 post('power')
 setInterval(()=>{if(economy==='auto'&&!document.hidden&&(!current().url||tasksOpen()))post('power')},60000)
}
