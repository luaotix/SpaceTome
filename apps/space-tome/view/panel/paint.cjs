// Build only. Transparent fourfold symbols are composed on the live panel.
// Each source cell is 32 × 32, centered on the same 24 × 24 drawing grid.
const fs=require('node:fs'), path=require('node:path');
const writeArt=require('../../../../scripts/art_webp.cjs');
const {chromium}=require('../../../../web/node_modules/playwright-core');
const logo=fs.readFileSync(path.join(__dirname,'SpaceTome.svg'),'utf8').match(/<path [^>]+>/)[0];
const symbols = [
  '<g transform="scale(.5)">'+logo+'</g>',
  // Two leaves with a turned corner, four-pane layout.
  '<path fill="#b1dcd0" d="M8 6H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-2H8Z"/><path fill="#f9fdfb" d="M8 2h11a2 2 0 0 1 2 2v10l-5 5H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2Z"/><path d="M16 19v-5h5M10 7h7m-7 3.5h4"/>',
  '<rect x="2" y="3" width="20" height="18" rx="3" fill="#f9fcff"/><path d="M10 3h9a3 3 0 0 1 3 3v5H10Z" fill="#accbd9"/><path d="M10 3v18"/>',
  // Notebook graph, keyboard.
  '<path fill="#b3d7e2" d="M3 19v-5l5-5 4 3 6-7h3v14Z" stroke="none"/><path d="M2 20h20M3 14l5-5 4 3 8-9m-5 0h5v5M6 17v-1m5 1v-2m5 2v-5m5 5V10"/>',
  '<rect x="1.5" y="4" width="21" height="16" rx="3.5" fill="#f5fcf9"/><path d="M4.5 15H20v3H4.5z" fill="#a9d8c9" stroke="none"/><path d="M5.5 8.5h.3m4 0h.3m4 0h.3m4 0h.3M5.5 12h.3m4 0h.3m4 0h.3m4 0h.3M8 16h8" stroke-width="1.9"/>',
  // Display typography, telemetry.
  '<rect x="2" y="2.5" width="20" height="19" rx="4" fill="#e1f1ea"/><path d="M6.5 9V7h11v2M12 7v10m-2.5 0h5"/>',
  '<rect x="1.5" y="3.5" width="21" height="15" rx="3" fill="#e5f1f6"/><path d="M8 21h8M2 12h5l2.5-5 4.5 8 2.5-5 1.5 2h4"/>',
  '<path d="m7 10 5 5 5-5" stroke-width="2" />',
  '<path d="m9 6 6 6-6 6" stroke-width="2" />',
  '<path d="m15 6-6 6 6 6" stroke-width="2" />',
];
const W=symbols.length*32,H=32,N=4;
const g=symbols.map((icon,i)=>{
  const ink=[2,3,6].includes(i)?'#345c74':'#195d55';
  const attrs=i?`transform="translate(1 1) scale(1.25)" fill="none" stroke="${ink}" stroke-width="1.55" stroke-linejoin="round" stroke-linecap="round"`:'';
  return `<g transform="translate(${i*32} 0)"><g ${attrs}>${icon}</g></g>`;
}).join('');
const svg=`<svg xmlns="http://www.w3.org/2000/svg" width="${W*N}" height="${H*N}" viewBox="0 0 ${W} ${H}">${g}</svg>`;
(async()=>{
 const browser=await chromium.launch({executablePath:path.join(process.env.ProgramFiles,'Google/Chrome/Application/chrome.exe'),headless:true,args:['--disable-background-networking','--disable-extensions']});
 try{
 const page=await browser.newPage();
 const bytes=await page.evaluate(async svg=>{
  const img=new Image();img.src='data:image/svg+xml;charset=utf-8,'+encodeURIComponent(svg);await img.decode();
  const cv=document.createElement('canvas');cv.width=img.width;cv.height=img.height;const ctx=cv.getContext('2d');ctx.drawImage(img,0,0);
  return cv.toDataURL('image/png').split(',')[1];
 },svg);
 writeArt(path.join(__dirname,'art.webp'),Buffer.from(bytes,'base64'));
 } finally{await browser.close()}
})()
