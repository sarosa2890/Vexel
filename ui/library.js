'use strict'
const closedTabs=[[],[]]
let visits=[],saved=[],privateSaved=[],jobs=[],shelf='history',dragTab=null,refreshJob
const bookmarks=()=>torMode?privateSaved:saved
function safeAddress(raw){
 try{
  const url=new URL(raw)
  if(!['http:','https:'].includes(url.protocol))return ''
  url.username='';url.password=''
  return url.href
 }catch{return ''}
}
function readList(key){
 try{return JSON.parse(localStorage.getItem(key)||'[]').filter(x=>x&&safeAddress(x.url)&&typeof x.title==='string')}catch{return []}
}
let historyWrite
function deferHistory(){
 if(!historyWrite)historyWrite=setTimeout(()=>{historyWrite=0;persist()},1500)
}
function persist(){
 try{
  localStorage.setItem('vexel.saved',JSON.stringify(saved))
  localStorage.setItem('vexel.visits',JSON.stringify(visits))
 }catch{toast('Недостаточно места для сохранения. Очистите историю.')}
}
function recordVisit(t,event,previous,privateMode){
 if(privateMode)return
 const url=safeAddress(t.url)
 if(!url)return
 if(event.title&&t.visit?.url===url&&visits.includes(t.visit)){
  t.visit.title=event.title.slice(0,300);deferHistory()
 }else if(event.url&&(event.loading===false||(!t.loading&&previous!==event.url))){
  if(url.length>8192)return
  if(visits[0]?.url===url)visits.shift()
  t.visit={url,title:(t.title||url).slice(0,300),time:Date.now()}
  visits.unshift(t.visit);visits.length=Math.min(1000,visits.length);persist()
 }else return
 if(!torMode&&shelf==='history'&&$('library').classList.contains('open'))renderList()
}
function markStar(){
 const url=safeAddress(current().url)
 const has=bookmarks().some(x=>x.url===url)
 $('star').disabled=!url
 $('star').classList.toggle('on',has)
 $('star').title=(has?'Удалить закладку':'Добавить закладку')+' (Ctrl+D)'
}
function starPage(){
 const t=current(),url=safeAddress(t.url)
 if(url.length>8192)return toast('Адрес слишком длинный для закладки')
 if(!url)return toast('Откройте сайт, чтобы добавить закладку')
 const list=bookmarks(),i=list.findIndex(x=>x.url===url)
 if(i<0){
  list.unshift({url,title:(t.title||url).slice(0,300),time:Date.now()})
  toast(torMode?'Закладка TorNET сохранена до закрытия браузера':'Закладка добавлена')
 }else{list.splice(i,1);toast('Закладка удалена')}
 if(!torMode)persist()
 markStar();renderList()
}
function openSite(url){
 closePanels();if(current().url)add()
 go(url,'DuckDuckGo')
}
function closeTab(t){
 const i=tabs.indexOf(t)
 if(i<0)return
 const url=safeAddress(t.url)
 if(url){
  const stack=closedTabs[+torMode]
  stack.unshift({url,pinned:t.pinned,index:i});stack.length=Math.min(stack.length,25)
 }
 post('close',{id:t.id});tabs.splice(i,1)
 if(!tabs.length)return add()
 if(active===t.id)select(tabs[Math.min(i,tabs.length-1)].id)
 else render()
}
function restoreTab(){
 const entry=closedTabs[+torMode].shift()
 if(!entry)return toast('Нет закрытых вкладок')
 const count=tabs.filter(t=>t.pinned).length
 const index=entry.pinned?Math.min(entry.index,count):Math.max(entry.index,count)
 tabs.splice(index,0,{id:++seq,pinned:entry.pinned});select(seq)
 go(entry.url,'DuckDuckGo')
}
function pinTab(t){
 if(!t.discarded&&!t.pinned&&(t.asleep||t.sleepPending))wake(t)
 tabs.splice(tabs.indexOf(t),1)
 t.pinned=!t.pinned
 t.idleSince=Date.now()
 tabs.splice(tabs.filter(x=>x.pinned).length,0,t);scheduleSleep()
 render()
}
function moveTab(t,target){
 if(!t||t===target||!!t.pinned!==!!target.pinned||!tabs.includes(t))return
 const i=tabs.indexOf(target)
 tabs.splice(tabs.indexOf(t),1);tabs.splice(i,0,t);render()
}
function control(parent,label,fn,symbol){
 const b=document.createElement('button')
 b.title=label;b.setAttribute('aria-label',label)
 if(symbol)b.innerHTML=icon(symbol)
 else b.textContent=label
 b.onclick=fn;parent.append(b);return b
}
function tabMenu(e,t){
 e.preventDefault()
 const m=$('tabMenu');m.replaceChildren()
 const option=(label,fn)=>control(m,label,()=>{closePanels();fn()})
 if(t){
  option(t.pinned?'Открепить вкладку':'Закрепить вкладку',()=>pinTab(t))
  if(safeAddress(t.url))option('Дублировать',()=>{add();go(safeAddress(t.url),'DuckDuckGo')})
  if(t.discarded)option('Загрузить заново',()=>select(t.id))
  else if(t.asleep){option('Разбудить',()=>wake(t));option('Выгрузить из памяти',()=>discardTabs([t]))}
  else if(canSleep(t))option('Усыпить вкладку',()=>nap(t))
  if(!t.pinned&&safeAddress(t.url))option(t.keep?'Разрешить автосон':'Не усыплять автоматически',()=>keepAwake(t))
  option('Закрыть вкладку',()=>closeTab(t))
  const others=tabs.filter(x=>x!==t&&!x.pinned)
  if(others.length)option('Закрыть остальные',()=>{select(t.id);others.forEach(closeTab)})
 }
 option('Вернуть закрытую вкладку',restoreTab).disabled=!closedTabs[+torMode].length
 m.style.left=Math.max(6,Math.min(e.clientX,innerWidth-264))+'px'
 panel('tabMenu')
}
function wireTab(b,t){
 b.onclick=e=>e.target.closest('[data-lucide="x"]')?closeTab(t):select(t.id)
 b.onauxclick=e=>{if(e.button===1)closeTab(t)}
 b.oncontextmenu=e=>tabMenu(e,t)
 b.draggable=true
 b.ondragstart=e=>{dragTab=t;e.dataTransfer.setData('text/plain',String(t.id));e.dataTransfer.effectAllowed='move'}
 b.ondragover=e=>{if(dragTab&&!!t.pinned===!!dragTab.pinned){e.preventDefault();b.classList.add('drop')}}
 b.ondragleave=()=>b.classList.remove('drop')
 b.ondrop=e=>{e.preventDefault();b.classList.remove('drop');moveTab(dragTab,t);dragTab=null}
 b.ondragend=()=>{dragTab=null;document.querySelectorAll('.drop').forEach(x=>x.classList.remove('drop'))}
}
function shortcut(action){
 closePanels()
 if(['history','bookmarks','downloads'].includes(action))return showShelf(action)
 switch(action){
  case 'tasks':return showTasks()
  case 'star':return starPage()
  case 'new':return add()
  case 'restore':return restoreTab()
  case 'close':return closeTab(current())
  case 'address':$('url').focus();$('url').select();return
  case 'next':case 'previous':return select(tabs[(tabs.indexOf(current())+(action==='next'?1:-1)+tabs.length)%tabs.length].id)
 }
}
function showShelf(name){
 shelf=name;$('filter').value=''
 panel('library');renderList();$('filter').focus()
 if(name==='downloads')post('downloads')
}
function bytes(n){
 if(n<1024)return n+' Б'
 if(n<1048576)return (n/1024).toFixed(1)+' КБ'
 return (n/1048576).toFixed(1)+' МБ'
}
function manage(job,arg){post('download_action',{key:job.key,arg,tor:torMode})}
function syncDownloads(){
 clearTimeout(refreshJob)
 const activeJobs=jobs.filter(j=>j.status==='running').length
 $('downloadsButton').classList.toggle('on',activeJobs>0)
 $('downloadsButton').title=activeJobs?'Загружается файлов: '+activeJobs:'Загрузки (Ctrl+J)'
 if(shelf==='downloads'&&$('library').classList.contains('open')){
  renderList()
  if(activeJobs)refreshJob=setTimeout(()=>post('downloads'),650)
 }
}
function jobRow(row,job){
 const labels={done:'Готово',running:'Загрузка',failed:'Ошибка',paused:'Приостановлено',cancelled:'Отменено'}
 const info=document.createElement('div')
 const title=document.createElement('strong');title.textContent=job.name;title.title=job.name
 const meta=document.createElement('span')
 meta.textContent=labels[job.status]+' · '+bytes(job.bytes)+(job.total>0?' / '+bytes(job.total):'')
 info.append(title,meta);row.append(info)
 const button=(label,action,symbol)=>control(row,label,()=>manage(job,action),symbol)
 if(job.status==='running'||job.status==='paused'){
  const bar=document.createElement('progress')
  if(job.total>0){bar.max=job.total;bar.value=job.bytes}
  info.append(bar)
  if(job.status==='running')button('Приостановить','pause','pause')
  else button('Продолжить','resume','play')
  button('Отменить','cancel','x')
 }else{
  if(job.status==='done')button('Показать в папке','reveal','folder-open')
  button('Убрать из списка','forget','x')
 }
}
function renderList(){
 const host=$('entries'),q=$('filter').value.trim().toLocaleLowerCase()
 const historyView=shelf==='history',files=shelf==='downloads'
 const all=files?jobs:historyView?(torMode?[]:visits):bookmarks()
 const list=all.filter(x=>[x.name,x.title,x.url].join(' ').toLocaleLowerCase().includes(q))
 for(const name of ['history','bookmarks','downloads'])$(name+'Tab').classList.toggle('on',name===shelf)
 $('summary').textContent=(torMode?'TorNET':'Обычный режим')+' · '+list.length
 $('clearList').hidden=!historyView||!all.length
 $('libraryHint').textContent=files?'Загрузки текущего сеанса. Удаление записи оставляет файл на диске.':torMode?(historyView?'Vexel не добавляет страницы TorNET в эту историю.':'Закладки TorNET доступны до закрытия браузера.'):''
 host.replaceChildren()
 if(!list.length){
  const empty=document.createElement('p')
  empty.textContent=q?'По запросу ничего не найдено':files?'Загрузок пока нет':historyView?'История пуста':'Нажмите звезду в адресной строке, чтобы добавить сайт.'
  host.append(empty)
 }
 let day=''
 for(const x of list){
  if(historyView){
   const date=new Date(x.time).toLocaleDateString('ru-RU',{day:'numeric',month:'long',year:'numeric'})
   if(day!==date){day=date;const h=document.createElement('small');h.textContent=day;host.append(h)}
  }
  const row=document.createElement('div');row.className='entry';host.append(row)
  if(files){jobRow(row,x);continue}
  const link=control(row,x.url,()=>openSite(safeAddress(x.url)))
  link.className='visit';link.replaceChildren()
  const top=document.createElement('strong'),sub=document.createElement('span')
  top.textContent=x.title
  sub.textContent=(historyView?new Date(x.time).toLocaleTimeString('ru-RU',{hour:'2-digit',minute:'2-digit'})+' · ':'')+x.url
  link.append(top,sub)
  if(!historyView)control(row,'Переименовать',()=>{
   const title=prompt('Название закладки',x.title)?.trim()
   if(title){x.title=title.slice(0,300);if(!torMode)persist();renderList()}
  },'pencil')
  control(row,'Удалить',()=>{
   all.splice(all.indexOf(x),1);if(!torMode)persist();markStar();renderList()
  },'x')
 }
 draw()
}
function setupLibrary(){
 visits=readList('vexel.visits');saved=readList('vexel.saved')
 click('star',starPage)
 click('libraryButton',()=>showShelf(torMode?'bookmarks':'history'))
 click('downloadsButton',()=>showShelf('downloads'))
 for(const name of ['history','bookmarks','downloads'])click(name+'Tab',()=>showShelf(name))
 $('filter').oninput=renderList
 click('clearList',()=>{
  if(!torMode&&shelf==='history'&&confirm('Очистить всю историю Vexel и список недавно закрытых вкладок?')){
   visits=[];closedTabs[0]=[];persist();renderList()
  }
 })
 $('plus').oncontextmenu=e=>tabMenu(e,null)
 $('tabs').onwheel=e=>{if(e.deltaY){e.preventDefault();$('tabs').scrollLeft+=e.deltaY}}
}
