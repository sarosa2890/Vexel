'use strict'
// Artwork is drawn once per size. Only stars, streaks and water use the moving layer.
const landscapes={
 fjord:['#061326','#163663','#5385af','#ffcfad','#fff9da','#5677a0','#284970','#122e50','#081e35','#041123','#244567'],
 amber:['#301c46','#8f465f','#fb895b','#ffcf85','#fff3bf','#c96b65','#8a455f','#542d50','#301d38','#160f24','#9a4955'],
 polar:['#02141f','#063b4a','#139285','#a3e6ba','#dcfff2','#438892','#1c616e','#09404e','#032636','#02151e','#155465']
}
function randomStream(seed){
 return ()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)/4294967296)
}
function paintStill(ctx,key){
 const {width:w,height:h}=ctx.canvas
 ctx.clearRect(0,0,w,h)
 if(!landscapes[key])return
 const rand=randomStream(918),c=landscapes[key]
 ctx.save()
 ctx.scale(w/1600,h/900)
 const poly=(color,...points)=>{
  ctx.fillStyle=color;ctx.beginPath()
  for(const [x,y] of points)ctx.lineTo(x,y)
  ctx.closePath();ctx.fill()
 }
 const gradient=(y,end,stops)=>{
  const grad=ctx.createLinearGradient(0,y,0,end)
  for(const [pos,color] of stops)grad.addColorStop(pos,color)
  ctx.fillStyle=grad;ctx.fillRect(0,y,1600,end-y)
 }
 gradient(0,684,[[0,c[0]],[.46,c[1]],[.82,c[2]],[1,c[3]]])
 for(let i=0;i<460;i++){
  const x=rand()*1600,y=rand()*490
  ctx.fillStyle='rgba(255,255,255,'+rand()*.78*(1-y/490)+')'
  const d=.6+rand()*1.8
  ctx.fillRect(x,y,d,d)
 }
 const sun=key==='amber',mx=sun?290:1270,my=sun?367:204
 ctx.save();ctx.translate(mx,my);ctx.scale(h/w*16/9,1)
 const glow=ctx.createRadialGradient(0,0,20,0,0,sun?380:190)
 glow.addColorStop(0,c[4]+'55');glow.addColorStop(1,c[4]+'00')
 ctx.fillStyle=glow;ctx.fillRect(-400,-400,800,800)
 ctx.fillStyle=c[4];ctx.beginPath();ctx.arc(0,0,sun?80:38,0,Math.PI*2);ctx.fill()
 ctx.restore()
 for(let i=0;i<46;i++){
  const x=rand()*1650,y=300+rand()*350
  poly(c[3]+'19',[x-210,y+10],[x,y-rand()*12],[x+rand()*270,y-4],[x+50,y+5])
 }
 function ridge(points,base,color,rough=1){
  const line=[]
  function split(a,b){
   if(b[0]-a[0]<5){line.push(a);return}
   const m=[(a[0]+b[0])/2,(a[1]+b[1])/2+(rand()-.5)*Math.sqrt(b[0]-a[0])*rough*2]
   split(a,m);split(m,b)
  }
  points.slice(1).forEach((b,i)=>split(points[i],b))
  line.push(points.at(-1))
  poly(color,...line,[points.at(-1)[0],base],[points[0][0],base])
  return line
 }
 ridge([[0,430],[365,475],[540,590],[640,560],[810,642],[920,578],[995,599],[1320,452],[1600,490]],682,c[5])
 for(const side of [0,1]){
  ctx.save()
  if(side){ctx.translate(1600,0);ctx.scale(-1,1)}
  const peak=side?379:321,x=side?154:198
  const path=ridge([[0,peak+65],[54,peak+86],[x,peak],[x+113,peak+133],[x+155,peak+116],[520,591],[680,654],[819,681]],684,c[6],1.5)
  ctx.save();ctx.clip()
  poly(c[5],[x,peak-40],[x+360,peak+260],[x+175,peak+188],[x+69,peak+90],[x+100,peak+168],[x+9,peak+63],[x-33,peak+108])
  for(const [u,v] of path){
   if(v>peak+125)continue
   const dy=rand()*(peak+130-v)*.8
   poly(c[3]+'80',[u-3,v-8],[u+6,v-3],[u+dy*.66,v+dy],[u+2,v+6],[u-13,v+19])
  }
  ctx.restore()
  ridge([[0,460],[80,447],[310,571],[425,553],[680,682]],684,c[7],.85)
  ctx.restore()
 }
 gradient(680,900,[[0,c[2]],[.33,c[10]],[1,c[9]]])
 for(let i=0;i<1700;i++){
  const x=rand()*1600,y=rand()*220
  ctx.fillStyle=rand()<.52?c[9]+'26':c[3]+'20'
  ctx.fillRect(x,y+680,rand()*(8+y*.32),1+rand()*1.5)
 }
 function pine(x,y,d,color){
  ctx.fillStyle=color;ctx.fillRect(x-d*.02,y-d,d*.04,d)
  for(let i=0;i<6;i++){
   const r=d*(.04+i*.023),top=y-d+i*d*.125
   poly(color,[x,top-d*.08],[x-r,top+d*.25],[x,top+d*.21],[x+r,top+d*.25])
  }
 }
 for(const side of [0,1]){
  ctx.save()
  if(side){ctx.translate(1600,0);ctx.scale(-1,1)}
  for(const [end,base,col] of [[side?710:560,706,c[8]],[side?432:630,776,c[9]],[side?605:374,909,c[9]]]){
   const line=ridge([[0,base-181],[end*.54,base-49],[end,base]],base,col,.48)
   for(const [x,y] of line)pine(x,y+4,7+(1-x/end)*(14+rand()*(base>800?218:75)),col)
  }
  ctx.restore()
 }
 ctx.restore()
}
function glints(ctx,key,t){
 const {width:w,height:h}=ctx.canvas,c=landscapes[key],rand=randomStream(62)
 ctx.clearRect(0,0,w,h)
 ctx.save();ctx.scale(w/1600,h/900)
 ctx.fillStyle=c[4]
 for(let i=0;i<85;i++){
  const x=rand()*1600,y=rand()*365
  ctx.globalAlpha=.42+.39*Math.sin(i+2*t)
  ctx.fillRect(x,y,2,2)
 }
 const k=(t%12)/1.45
 if(k<1){
  ctx.globalAlpha=Math.sin(k*Math.PI)
  const x=1070-480*k,y=58+195*k
  const tail=ctx.createLinearGradient(x,y,x+129,y-52)
  tail.addColorStop(0,c[4]);tail.addColorStop(1,c[4]+'00')
  ctx.strokeStyle=tail;ctx.lineWidth=1.6;ctx.beginPath();ctx.moveTo(x,y);ctx.lineTo(x+129,y-52);ctx.stroke()
 }
 for(let i=0;i<150;i++){
  const y=rand(),x=815+(rand()-.5)*(250+y*320)
  ctx.globalAlpha=(.28+.26*Math.cos(i+3*t))*(1-y*.82)
  ctx.fillRect(x+Math.sin(i+t)*16,682+y*199,rand()*47+3,1.5)
 }
 ctx.restore()
}
