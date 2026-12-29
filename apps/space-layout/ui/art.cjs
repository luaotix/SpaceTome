// Rebuild only when the illustration or symbols change. The executable embeds three lossless WebP assets.
const writeArt=require('../../../scripts/art_webp.cjs')
const {chromium}=require('../../../web/node_modules/playwright-core')
const path=require('node:path')
const glyph={forward:'M9 6l6 6-6 6',
 brand:'<rect x="2" y="2" width="20" height="20" rx="4"/><path d="M9 3v18m1-11h11"/><rect x="12" y="13" width="7" height="6" rx="1" fill="currentColor" stroke="none"/>',
 down:'M6 9l6 6 6-6',add:'M5 12h14M12 5v14',folder:'M2 7V5a1 1 0 0 1 1-1h6l2 3h10a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1ZM2 10h20',
 newfolder:'M2 7V5a1 1 0 0 1 1-1h6l2 3h10a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1ZM9 14h6m-3-3v6',
 layers:'M2 8l10-5 10 5-10 5zM2 12l10 5 10-5M2 16l10 5 10-5',single:'M4 4h16v16H4zM4 9h16',
 theme:'M21 12a9 9 0 1 1-9-9c5 0 9 3.8 9 7 0 4-3 4-5 4-3 0-4 1-2 4 1 2-.5 3-2 3M7 11h.7m1.8-4h.7M14 7h.7m2.3 3h.7',
 pin:'M8 3h8l-1 8 4 4H5l4-4zM12 15v7',minus:'M5 12h14',max:'M5 5h14v14H5z',close:'M5 5l14 14M19 5L5 19',edit:'M4 16L16.5 3.5a1.6 1.6 0 0 1 2.3 0l1.7 1.7a1.6 1.6 0 0 1 0 2.3L8 20l-5 1zM14 6l4 4',
 play:'M6 4l14 8-14 8z',restore:'M3 5v6h6M4 10a8 8 0 1 1 2 8',
 monitor:'M3 4h18a1 1 0 0 1 1 1v11a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1ZM12 17v4m-5 0h10',
 more:'<circle cx="5" cy="12" r="1" fill="currentColor"/><circle cx="12" cy="12" r="1" fill="currentColor"/><circle cx="19" cy="12" r="1" fill="currentColor"/>',
 auto:'M20 10a8 8 0 0 0-14-4L3 9m0-6v6h6M4 14a8 8 0 0 0 14 4l3-3m0 6v-6h-6',
 power:'M12 2v10M7 5a9 9 0 1 0 10 0',info:'M12 11v5m0-9v.2M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0',back:'M14 5l-7 7 7 7',
 check:'M4 12l5 5L20 6',eye:'M2 12Q12-4 22 12Q12 28 2 12M15 12a3 3 0 1 0-6 0 3 3 0 0 0 6 0',
 left:'M3 3h18v18H3ZM8 6v12',right:'M3 3h18v18H3ZM16 6v12',top:'M3 3h18v18H3ZM6 8h12',bottom:'M3 3h18v18H3ZM6 16h12',free:'M3 9V3h6m6 0h6v6M3 15v6h6m6 0h6v-6M8 8h8v8H8z',
 grid0:'M2 4h20v16H2zM10 4v16m0-8h12',grid1:'M2 4h20v16H2zM14 4v16',grid2:'M2 4h20v16H2zM2 12h20M11 4v8',grid3:'M2 4h20v16H2zM7 4v16', grid4:'M2 4h20v16H2zM8 4v16m8-16v16',
}
function svg(path,w=18,v=24){return '<svg width="'+w+'" height="'+w+'" viewBox="0 0 '+v+' '+v+'" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'+(path.startsWith('<')?path:'<path d="'+path+'"/>')+'</svg>'}
const icons=[
'<path fill="#7559c3" d="M3 18 6 7 14 1l7 13-5 9-8-1z"/><path fill="#a791ed" d="M6 7 14 1l-3 9-8 8z"/><path fill="#523d99" d="m3 18 8-8 5 13-8-1z"/><path fill="#9073db" d="m11 10 7-3 3 7-5 9z"/><path fill="#d1bfff" d="M14 1l4 6-7 3z"/>',
'<circle cx="12" cy="12" r="10.5" fill="#4f91cb"/><path d="M2 12h20M12 2c-6 5-6 15 0 20 6-5 6-15 0-20M5 5.5q7 4 14 0M5 18.5q7-4 14 0" stroke="#eaf8ff" stroke-width="1.2"/>',
'<rect x="2" y="5" width="16" height="17" rx="3" fill="#529e98"/><path d="M6 4Q6 2 8 2h12q2 0 2 2v10l-6 6H8q-2 0-2-2Z" stroke="#267770" fill="#effbf8" stroke-width="1.5"/><path d="M16 20v-5q0-1 1-1h5M10 7h8m-8 4h5" stroke="#267770" stroke-width="1.5"/>',
'<path fill="#dea143" d="M1 5q0-2 2-2h6l3 3h9q2 0 2 2v10H1z"/><path fill="#f5c96c" d="M1 9h22v10q0 2-2 2H3q-2 0-2-2z"/><path fill="#cb8b36" d="M13 15h7v2h-7z"/>',
'<rect x="4" y="2" width="16" height="20" rx="2" fill="#c36766"/><path d="M8 7h8M8 11h8m-8 4h5" stroke="white"/>',
'<rect x="2" y="3" width="20" height="18" rx="4" fill="#5878a7"/><path stroke="white" d="m6 9 4 3-4 3m6 0h5"/>',
'<circle cx="12" cy="12" r="11" fill="#4f969a"/><path fill="white" d="M10 6v8a3 3 0 1 0 2 3v-7l6-1V5z"/>']

const keys='brand auto info pin minus close newfolder add down forward edit check eye back left right top bottom monitor more folder layers single theme max play restore power free grid0 grid1 grid2 grid3 grid4'.split(' ')
async function render(){
  const browser=await chromium.launch({executablePath:process.env.CHROME_PATH || 'C:/Program Files/Google/Chrome/Application/chrome.exe',headless:true,args:['--disable-background-networking','--disable-gpu']})
  try{
    const p=await browser.newPage({deviceScaleFactor:2,offline:true})
    await p.setContent('<canvas id="sky"></canvas>')
    await p.addScriptTag({path:path.join(__dirname,'sky.js')})
    for(const day of [true,false]){
      const png=await p.evaluate(day=>{panorama(day);return document.querySelector('#sky').toDataURL().split(',')[1]},day)
      writeArt(path.join(__dirname,day?'hills.webp':'aurora.webp'),Buffer.from(png,'base64'))
    }
    const cells=keys.map(k=>svg(glyph[k],36)).concat(icons.slice(0,3).map(v=>svg('<g stroke="none">'+v+'</g>',36)))
    await p.setViewportSize({width:cells.length*36,height:36})
    await p.setContent('<!doctype html><style>body{margin:0;display:flex;color:#213d36}</style>'+cells.join(''))
    writeArt(path.join(__dirname,'symbols.webp'), await p.screenshot({omitBackground:true}))
  }finally{await browser.close()}
}
render().catch(e=>{console.error(e);process.exitCode=1})
