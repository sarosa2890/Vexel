(()=>{
 const busy=doc=>{
  if(doc.pictureInPictureElement||doc.fullscreenElement)return true
  for(const el of doc.querySelectorAll('video,audio')){
   if((!el.paused&&!el.ended)||el.srcObject?.active)return true
  }
  for(const frame of doc.querySelectorAll('iframe')){
   if(/microphone|camera|display-capture/i.test(frame.allow))return true
   if(frame.contentDocument&&busy(frame.contentDocument))return true
  }
  return false
 }
 return document.readyState==='complete'&&!busy(document)
})()
