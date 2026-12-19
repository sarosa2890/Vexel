'use strict'
const schemes={
 graphite:['Графит','#0d0e12','#171921','#00e5ee'],
 tide:['Глубина','#090f20','#131e38','#88afff'],
 pine:['Хвоя','#071512','#112721','#58e5b3'],
 ember:['Терракота','#1c1111','#2c1e1e','#ff996b'],
 iris:['Ирис','#150f20','#241b33','#c6a0ff'],
 chalk:['Фарфор','#e4e9f1','#f8faff','#006a86']
}
const papers={fjord:'Сумерки',amber:'Закат',polar:'Полярная ночь',waves:'Рельеф',plain:'Без обоев',own:'Моё фото'}
const initialLook={theme:'graphite',paper:'fjord',accent:'',motion:true,dimming:10,typeface:'Manrope',rounded:false,showBrand:true,showActions:true,showClock:true,seconds:false}
const appearanceKey='vexel.appearance'
let look={...initialLook},still,photoURL
const switches=Object.keys(initialLook).filter(k=>typeof initialLook[k]==='boolean')
function loadLook(){
 try{
  const v=JSON.parse(localStorage.getItem(appearanceKey))||{}
  for(const key of switches)if(typeof v[key]==='boolean')look[key]=v[key]
  if(typeof v.theme==='string'&&Object.hasOwn(schemes,v.theme))look.theme=v.theme
  if(typeof v.paper==='string'&&Object.hasOwn(papers,v.paper))look.paper=v.paper
  if(typeof v.accent==='string'&&/^#[a-f0-9]{6}$/i.test(v.accent))look.accent=v.accent
  if(['Manrope','Segoe UI','Jet'].includes(v.typeface))look.typeface=v.typeface
  if(Number.isInteger(v.dimming)&&v.dimming>=0&&v.dimming<=85)look.dimming=v.dimming
 }catch{}
}
function contrastColor(hex,light){
 const rgb=hex.slice(1).match(/../g).map(x=>parseInt(x,16))
 function lum(){
  return rgb.reduce((sum,n,i)=>sum+[.2126,.7152,.0722][i]*(n<=10?n/3294.6:((n/255+.055)/1.055)**2.4),0)
 }
 while(light?lum()>.14:lum()<.34){
  for(let i=0;i<3;i++)rgb[i]=Math.round(rgb[i]*.9+(light?0:25.5))
 }
 return 'rgb('+rgb.join(',')+')'
}
function applyLook(save=true){
 const root=document.documentElement,[,bg,panelColor,accent]=schemes[look.theme],light=look.theme==='chalk'
 root.classList.toggle('light',light)
 root.classList.toggle('round',look.rounded)
 const a=contrastColor(look.accent||accent,light)
 for(const [key,value] of Object.entries({bg,panel:panelColor,a,font:look.typeface,dim:look.dimming/100}))root.style.setProperty('--'+key,value)
 root.dataset.paper=look.paper
 $('tint').value=look.accent||accent
 $('typeface').value=look.typeface
 $('dimming').value=look.dimming
 $('percent').value=look.dimming+'%'
 for(const key of switches)$(key).checked=look[key]
 $('seconds').disabled=!look.showClock
 $('motion').disabled=look.paper==='plain'
 $('clockBox').hidden=!look.showClock
 document.querySelector('.brand').hidden=!look.showBrand
 document.querySelector('main .quick').hidden=!look.showActions
 for(const el of document.querySelectorAll('[data-setting]')){
  el.setAttribute('aria-pressed',String(look[el.dataset.setting]===el.value))
 }
 $('forget').hidden=!photoURL
 $('gallery').lastChild.hidden=!photoURL
 $('gallery').lastChild.firstChild.style.backgroundImage=photoURL?'url('+photoURL+')':'none'
 still.style.backgroundImage=look.paper==='own'&&photoURL?'url('+photoURL+')':'none'
 if(save){
  try{localStorage.setItem(appearanceKey,JSON.stringify(look))}catch{toast('Не удалось сохранить оформление')}
 }
 const preview=document.querySelector('#gallery [value=waves] canvas')
 drawWaves(preview.getContext('2d'),prepareWaves(preview),0,a)
 if(still.dataset.cache?.split('/')[0]!==look.paper||look.paper==='waves')size()
 scene()
}
function swatch(parent,key,value,label){
 const b=document.createElement('button')
 b.value=value;b.dataset.setting=key;b.title=label;b.setAttribute('aria-label',label)
 b.onclick=()=>{
  look[key]=value
  if(key==='theme')look.accent=''
  applyLook()
 }
 $(parent).append(b)
 return b
}
// Store a single raster separately from bookmarks and preference quotas.
async function photoStore(action,blob){
 const db=await new Promise((resolve,reject)=>{
  const req=indexedDB.open('vexel.wallpaper',1)
  req.onupgradeneeded=()=>req.result.createObjectStore('images')
  req.onerror=()=>reject(req.error);req.onsuccess=()=>resolve(req.result)
 })
 try{
  return await new Promise((resolve,reject)=>{
   const tx=db.transaction('images',action==='get'?'readonly':'readwrite')
   const store=tx.objectStore('images')
   const req=action==='put'?store.put(blob,'cover'):store[action]('cover')
   tx.oncomplete=()=>resolve(req.result);tx.onabort=()=>reject(tx.error)
  })
 }finally{db.close()}
}
function setPhoto(blob){
 if(photoURL)URL.revokeObjectURL(photoURL)
 photoURL=blob?URL.createObjectURL(blob):null
 if(!blob&&look.paper==='own')look.paper='fjord'
 }
async function uploadPhoto(){
 const input=$('photo'),file=input.files[0]
 if(!file)return
 input.value=''
 if(!['image/png','image/webp','image/jpeg'].includes(file.type)||file.size>16*1024*1024)return toast('Выберите PNG, JPEG или WebP до 16 МБ')
 $('choose').disabled=true
 try{
  const image=await createImageBitmap(file)
  const scale=Math.min(1,2560/image.width,1600/image.height)
  const temp=document.createElement('canvas')
  temp.width=Math.max(1,Math.round(image.width*scale));temp.height=Math.max(1,Math.round(image.height*scale))
  temp.getContext('2d').drawImage(image,0,0,temp.width,temp.height);image.close()
  const blob=await new Promise(resolve=>temp.toBlob(resolve,'image/jpeg',.91))
  if(!blob)throw Error()
  await photoStore('put',blob)
  look.paper='own';setPhoto(blob);applyLook()
 }catch{toast('Не удалось прочитать или сохранить изображение')}
 finally{$('choose').disabled=false}
}
function initAppearance(){
 loadLook()
 still=document.createElement('canvas');still.setAttribute('aria-hidden','true');still.id='still';canvas.before(still)
 for(const [key,[label,bg,surface,accent]] of Object.entries(schemes)){
  const b=swatch('palettes','theme',key,label)
  const sample=document.createElement('span')
  sample.style.background=bg;sample.style.color=accent;sample.style.setProperty('--sample',surface)
  b.append(sample,label)
 }
 for(const color of ['', '#55d6ff','#7a92ff','#c79aff','#fb829e','#ffac60','#62dfaa']){
  const b=swatch('accents','accent',color,color||'Цвет темы')
  if(color)b.style.background=color
  else b.innerHTML=icon('rotate-ccw')
 }
 $('accents').append($('tint').parentNode)
 for(const [key,label] of Object.entries(papers)){
  const b=swatch('gallery','paper',key,label),sample=document.createElement('canvas')
  sample.width=320;sample.height=160
  paintStill(sample.getContext('2d'),key)
  b.append(sample,label)
 }
 for(const b of $('categories').children)b.onclick=()=>{
  for(const item of $('categories').children){
   $(item.dataset.page).hidden=item!==b
   item.setAttribute('aria-pressed',String(item===b))
  }
  $('appearance').querySelector('.options').scrollTop=0
 }
 $('categories').firstChild.click()
 for(const key of switches)$(key).onchange=()=>{look[key]=$(key).checked;applyLook()}
 $('typeface').onchange=()=>{look.typeface=$('typeface').value;applyLook()}
 $('tint').oninput=()=>{look.accent=$('tint').value;applyLook()}
 $('dimming').oninput=()=>{look.dimming=+$('dimming').value
  document.documentElement.style.setProperty('--dim',look.dimming/100)
  $('percent').value=look.dimming+'%'}
 $('dimming').onchange=()=>applyLook()
 click('defaults',()=>{look={...initialLook};applyLook()})
 click('choose',()=>$('photo').click())
 $('photo').onchange=uploadPhoto
 click('forget',async()=>{
  try{await photoStore('delete');setPhoto(null);applyLook()}catch{toast('Не удалось удалить фото')}
 })
 for(const id of ['customize','paint'])click(id,()=>{
  $('appearance').inert=false;panel('appearance');$('appearance').querySelector('.close').focus()
 })
 new MutationObserver(()=>{$('appearance').inert=!$('appearance').classList.contains('open');scene()})
  .observe($('appearance'),{attributes:true,attributeFilter:['class']})
 applyLook(false)
 photoStore('get').then(blob=>{if(blob||look.paper==='own'){setPhoto(blob);applyLook(false)}}).catch(()=>{if(look.paper==='own'){look.paper='fjord';applyLook(false);toast('Фото недоступно')}})
}
