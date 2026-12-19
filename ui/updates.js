'use strict'
let updateState='idle',nextVersion='',updateTimer,testingBuild=false
const sessionKey='vexel.updateSession'
function rememberTabs(){
 if(updateState!=='ready'||!nextVersion)return
 const group=torMode?spaces[0]:{tabs,active}
 const data=group.tabs.map(t=>({url:safeAddress(t.url),pinned:!!t.pinned,keep:!!t.keep}))
 localStorage.setItem(sessionKey,JSON.stringify({version:nextVersion,tabs:data,index:group.tabs.findIndex(t=>t.id===group.active)}))
}
function resumeTabs(version){
 const raw=localStorage.getItem(sessionKey)
 if(!raw)return
 localStorage.removeItem(sessionKey)
 try{
  const snapshot=JSON.parse(raw)
  if(snapshot.version!==version||!Array.isArray(snapshot.tabs)||!snapshot.tabs.length||torMode||tabs.length!==1||current().url)return
  const restored=snapshot.tabs.map(t=>{
   const url=safeAddress(t.url)
   return {id:++seq,url,pinned:!!t.pinned,keep:!!t.keep,discarded:!!url,asleep:!!url}
  })
  tabs=restored
  spaces[0].tabs=tabs
  select((tabs[snapshot.index]||tabs[0]).id)
 }catch{toast('Не удалось восстановить вкладки обновления')}
}
function scheduleUpdate(){
 clearTimeout(updateTimer)
 if(testingBuild||!$('autoUpdate').checked||updateState==='ready'||torMode)return
 const elapsed=Date.now()-Number(localStorage.getItem('vexel.checkedAt')||0)
 const delay=elapsed>=0&&elapsed<21600000?21600000-elapsed:12000
 updateTimer=setTimeout(()=>{if(!torMode&&$('autoUpdate').checked)post('update_check')},delay)
}
function updateButtons(){
 const ready=updateState==='ready'
 $('updateButton').classList.toggle('available',ready)
 $('checkUpdates').disabled=torMode||updateState==='checking'
 $('checkUpdates').hidden=ready
 $('restartUpdate').hidden=!ready
 $('restartUpdate').disabled=torMode
 $('updateHint').textContent=torMode?'Проверка обновлений приостановлена в TorNET.':$('autoUpdate').checked?
 'Vexel проверяет GitHub раз в 6 часов и устанавливает проверенное обновление при закрытии браузера.':
 'Нажмите «Проверить», чтобы найти и скачать обновление. Для установки потребуется перезапуск.'
}
function updateInfo(info){
 updateState=info.state
 const messages={checking:'Проверяем GitHub и загружаем новую версию…',current:'Установлена последняя стабильная версия.',paused:'Проверка приостановлена.',error:'Не удалось проверить обновления. '+(info.message||''),ready:'Версия '+info.version+' готова к установке.'}
 $('updateStatus').textContent=messages[info.state]||''
 if(info.state==='ready'){
  nextVersion=info.version
  toast(messages.ready)
  if($('autoUpdate').checked)try{rememberTabs()}catch{toast('Недостаточно места для сохранения вкладок')}
 }
 if(info.state!=='checking'){
  if(info.state==='current'||info.state==='error'){
   try{localStorage.setItem('vexel.checkedAt',String(Date.now()-(info.state==='error'?20700000:0)))}catch{}
  }
  scheduleUpdate()
 }
 updateButtons()
}
function setupUpdates(v){
 testingBuild=v.testing
 $('buildInfo').textContent='Vexel '+v.version+'  ·  '+(v.portable?'Portable':'Setup')+'  ·  Windows x64'
 $('autoUpdate').checked=localStorage.getItem('vexel.autoUpdate')!=='off'
 $('autoUpdate').onchange=()=>{
  const enabled=$('autoUpdate').checked
  localStorage.setItem('vexel.autoUpdate',enabled?'on':'off')
  post('update_auto',{arg:enabled})
  if(!enabled)localStorage.removeItem(sessionKey)
  else if(updateState==='ready')rememberTabs()
  scheduleUpdate();updateButtons()
 }
 click('updateButton',()=>{panel('updates');updateButtons()})
 click('checkUpdates',()=>post('update_check'))
 click('restartUpdate',()=>{
  if(torMode||updateState!=='ready')return
  if(!confirm('Перезапустить Vexel? Обычные вкладки откроются снова. Несохранённые формы и временные вкладки TorNET будут закрыты.'))return
  try{persist();rememberTabs()}catch{return toast('Не удалось сохранить вкладки')}
  post('update_install')
 })
 resumeTabs(v.version)
 post('update_auto',{arg:$('autoUpdate').checked})
 scheduleUpdate();updateButtons()
}
