// Unprivileged page script. The host checks the real origin and opens a
// confirmation in the shell. No install or file API is exposed here.
(()=>{
 // Web content and browser chrome are separate child views.
 const dismiss=e=>{if(e.isTrusted)window.chrome.webview.postMessage('vexel-dismiss-popup')}
 addEventListener('pointerdown',dismiss,true)
 addEventListener('keydown',e=>{if(e.key==='Escape')dismiss(e)},true)
 if(window.top!==window||location.origin!=='https://chromewebstore.google.com')return
 const detail=()=>/^\/detail\/(?:[^/]+\/)?[a-p]{32}(?:\/|$)/.test(location.pathname)
 const label=/^(add to (chrome|edge|chromium)|добавить в (chrome|edge)|установить( расширение)?|установить в (chrome|edge)|установить в vexel)$/i
 function action(el){
  const button=el?.closest?.('button,[role=button]')
  if(!button||!detail())return
  const texts=[button.innerText,button.getAttribute('aria-label')]
  return texts.some(t=>t&&label.test(t.trim()))?button:null
 }
 window.addEventListener('click',e=>{
  if(!e.isTrusted||!action(e.target))return
  e.preventDefault();e.stopImmediatePropagation()
  window.chrome.webview.postMessage('vexel-store-offer')
 },true)
 let queued=false
 function refresh(){
  queued=false
  if(!detail())return
  for(const button of document.querySelectorAll('button,[role=button]')){
   if(!action(button)||button.innerText.trim()==='Установить в Vexel')continue
   button.textContent='Установить в Vexel'
   button.removeAttribute('disabled');button.removeAttribute('aria-disabled')
  }
 }
 document.addEventListener('DOMContentLoaded',()=>{
  new MutationObserver(()=>{if(!queued){queued=true;requestAnimationFrame(refresh)}})
   .observe(document.body,{childList:true,subtree:true})
  refresh()
 },{once:true})
})()
