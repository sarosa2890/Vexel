// This bridge is installed only in the extension's own popup WebView.
(()=>{
 if(window!==window.top||location.protocol!=='chrome-extension:')return
 const send=message=>window.chrome.webview.postMessage(JSON.stringify(message))
 addEventListener('keydown',e=>{if(e.key==='Escape')send({close:true})},true)
 const active=__VEXEL_ACTIVE__
 // A WebView2 extension popup is hosted in a new WebView, not a Chrome
 // window. For an explicit active-tab query, select the matching real tab.
 const tabs=globalThis.chrome?.tabs
 if(active&&tabs?.query){
  const query=tabs.query.bind(tabs)
  tabs.query=(opts,callback)=>{
   if(!opts?.active||(!opts.currentWindow&&!opts.lastFocusedWindow))return query(opts,callback)
   const result=new Promise(resolve=>{
    query({},all=>{
     const found=all?.find(t=>t.url===active.url)
     resolve([{...(found||active),active:true,highlighted:true}])
    })
   })
   if(callback){result.then(callback);return}
   return result
  }
 }
 addEventListener('DOMContentLoaded',()=>{
  const report=()=>{
   const r=document.body.getBoundingClientRect()
   send({width:Math.ceil(Math.max(document.body.scrollWidth,r.width)+r.left*2),
         height:Math.ceil(Math.max(r.height,document.body.scrollHeight)+r.top*2)})
  }
  new ResizeObserver(report).observe(document.body)
  report()
 },{once:true})
})()
