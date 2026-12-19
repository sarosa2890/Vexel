;(async()=>{
 const wait=ms=>new Promise(r=>setTimeout(r,ms))
 const until=async f=>{let n=0;while(!f()){if(++n>300)throw Error(String(f));await wait(50)}}
 try{
 const start=performance.now()
 for(let n=1;n<=30;n++){
  if(n>1)add()
  go('http://127.0.0.1:19058/bench?'+n)
  await until(()=>current().title?.split(' ').length===3&&!current().loading)
  if([1,10,30].includes(n)){
   if(n>1){
    sleepDelay=60000
    for(const t of tabs.slice(0,-1))t.idleSince=Date.now()-62000
    scheduleSleep()
    await until(()=>tabs.filter(t=>t.asleep).length===n-1)
   }
   post('bench',{n,ms:performance.now()-start})
   await wait(7500)
  }
 }
 const check=(ok,name)=>{if(!ok)throw Error(name);post('pass',{name})}
 const first=tabs[0],before=first.title
 await wait(1200)
 check(first.title===before,'sleep freezes timer')
 shortcut('tasks')
 await until(()=>stats&&stats.ram>0&&stats.cpu!=null)
 post('stats',{count:Object.keys(stats.ids).length,ram:stats.ram,cpu:stats.cpu})
 check($('taskRows').children.length===30&&stats.ids[active],'task manager')
 closePanels()
 select(first.id)
 await until(()=>!first.asleep&&first.title!==before)
 check(first.title.endsWith('@200'),'scroll position')
 check(first.title.split(' ')[0]===before.split(' ')[0]&&first.title.split(' ')[2]===before.split(' ')[2],'resume same document and form')
 pinTab(first);select(tabs[1].id)
 first.idleSince=0;scheduleSleep();await wait(300)
 check(!first.asleep&&!first.sleepPending,'pinned excluded')
 pinTab(first);keepAwake(first);first.idleSince=0;scheduleSleep()
 await wait(300)
 check(!first.sleepPending&&!first.asleep,'manual exception')
 keepAwake(first)
 nap(first);select(first.id);await wait(400)
 check(!first.asleep&&!first.sleepPending&&current()===first,'immediate reactivation')
 const tick=first.title;await until(()=>first.title!==tick)
 const released=tabs.filter(t=>t.asleep)
 for(const t of released)post('discard',{id:t.id,tor:false})
 await until(()=>released.every(t=>t.discarded))
 post('bench',{n:"30-discard",ms:performance.now()-start})
 await wait(7500)
 const reload=released[0],oldTitle=reload.title
 select(reload.id)
 await until(()=>!reload.loading&&reload.title!==oldTitle&&reload.title?.split(' ').length===3)
 check(!reload.discarded&&reload.url.includes('/bench?'),'discard and reload')
 post('done',{ok:true})
 }catch(e){post('done',{ok:false,error:String(e)})}
})()
