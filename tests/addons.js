;(async()=>{
 const id="ddkjiahejlhfcafbddmgiahcphecmpfh"
 let items=[],probe=null,error='',torEnabled=null
 const before=window.receive
 window.receive=v=>{
  before(v)
  if('torEnabled' in v)torEnabled=v.torEnabled
  if(v.items){items=v.items;post('registry',{items:items.map(({icon,...r})=>r)})}
  if(v.probe)probe=JSON.parse(v.probe)
  if(v.error){error=v.error;post('problem',{error})}
 }
 const sleep=ms=>new Promise(r=>setTimeout(r,ms))
 const wait=async(f,ms=12000)=>{
  const t=Date.now()
  while(!f()){if(error||Date.now()-t>ms)throw Error(error||'timeout '+f);await sleep(100)}
 }
 const check=(ok,name)=>{if(!ok)throw Error(name);post('pass',{name})}
 const visit=async(n,blocked)=>{
  add();go('http://127.0.0.1:19058/filter?'+n)
  await wait(()=>current().title?.startsWith('?'+n+' '))
  check(current().title==='?'+n+' ok '+(blocked?'blocked':'ok'),'probe '+n)
 }
 const popupTest=async(item)=>{
  probe=null
  const selected=active
  check(pins.includes(item.id),'auto pin '+item.name)
  const button=[...$('pins').children].find(b=>b.title===item.name)
  check(!!button?.querySelector('img'),'toolbar icon')
  const opened=()=>popupId===item.id
  const closed=()=>popupId===null
  button.click();await wait(opened)
  await sleep(1300)
  post('test_focus');await sleep(700)
  check(opened()&&button.ariaExpanded==='true','survives focus loss '+item.name)
  post('probe_popup');await wait(()=>probe)
  check(probe.url.endsWith('popup.html')&&active===selected,'real popup '+item.name)
  if(item.id===id)check(probe.text.includes('127.0.0.1'),'active site')
  button.click();await wait(closed)
  check($('closePopup').hidden,'toggle closes popup')
  $('ext').click()
  document.querySelector('.openAddon').click();await wait(opened)
  await sleep(800)
  post('test_escape');await wait(closed)
  check(true,'Escape from menu popup')
  button.click();await wait(opened)
  await sleep(800)
  post('test_click_page');await wait(closed)
  check(true,'outside click')
  add()
  button.click();await wait(opened)
  await sleep(1000)
  check(opened(),'new tab popup')
  $('closePopup').click();await wait(closed)
  select(selected)
 }
 try{
  add();go('http://127.0.0.1:19058/single-page')
  await wait(()=>current().url?.endsWith('/details/second'))
  check($('url').value.endsWith('/details/second'),'single page navigation')
  await visit(1,false)
  $('ext').click();$('lite').click()
  await wait(()=>items.length===1,120000)
  check(items[0].loaded&&items[0].settings,'registered')
  check(items[0].torAllowed===false,'Tor opt-in default')
  const checkTor=async expected=>{
   torEnabled=null
   post('test_tor_access',{arg:id})
   await wait(()=>torEnabled!==null)
   check(torEnabled===expected,'Tor WebView2 extension enabled = '+expected)
  }
  await checkTor(false)
  post('tor_access',{arg:id,allow:true});await wait(()=>items[0].torAllowed)
  await checkTor(true)
  post('tor_access',{arg:id,allow:false});await wait(()=>!items[0].torAllowed)
  await checkTor(false)
  check(items[0].loaded,'ordinary profile stays enabled')
  closePanels()
  await visit(2,true)
  await popupTest(items[0])
  post('toggle',{arg:id});await wait(()=>!items[0].on)
  await visit(3,false)
  post('toggle',{arg:id});await wait(()=>items[0].loaded)
  await visit(4,true)
  add();post('go',{id:active,protected:false,options:id})
  await wait(()=>current().title?.includes('uBlock')||current().title?.includes('uBO'))
  check(current().url.startsWith('chrome-extension://'+id+'/'),'dashboard')
  post('delete',{arg:id});await wait(()=>!items.length)
  await visit(5,false)
  const google='aapbdbdomjkkjkaonfhkkikfgjllcleb'
  add();go('https://chromewebstore.google.com/detail/google-translate/'+google)
  await wait(()=>current().store===google && !current().loading,30000)
  check(!$('install').hidden,'store detail')
  $('install').click()
  await wait(()=>items.length===1,120000)
  check(items[0].id===google&&items[0].loaded,'Google Translate')
  await visit(6,false)
  await popupTest(items[0])
  check(probe.input,'translation input')
  post('done',{ok:true})
 }catch(e){post('done',{ok:false,error:String(e)})}
})()
