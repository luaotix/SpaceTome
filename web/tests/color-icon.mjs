// Render the SpaceColor SVG to a Windows multi-size icon. Run in web/.
import { chromium } from 'playwright-core';
import { existsSync,readFileSync,writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
const executablePath = ['Google/Chrome/Application/chrome.exe','Microsoft/Edge/Application/msedge.exe']
  .flatMap(file => [process.env.ProgramFiles,process.env['ProgramFiles(x86)'],process.env.LOCALAPPDATA]
    .filter(Boolean).map(root => resolve(root,file))).find(existsSync);
const browser = await chromium.launch({executablePath,headless:true,args:['--disable-background-networking']});
try {
  const svg = readFileSync('../apps/space-tome/view/picker/SpaceColor.svg','utf8');
  const page = await browser.newPage();
  const sizes = [16,20,24,32,40,48,64,128,256];
  const head = Buffer.alloc(6+16*sizes.length);
  head[2]=1; head[4]=sizes.length;
  const parts=[head];
  let offset=head.length;
  for(const [i,n] of sizes.entries()){
    const data = await page.evaluate(async ({svg,n})=>{
      const img = new Image();
      img.src = 'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(svg.replaceAll('="64"','="'+n+'"'));
      await img.decode();
      const canvas=document.createElement('canvas');
      canvas.width=canvas.height=n;
      canvas.getContext('2d').drawImage(img,0,0);
      return canvas.toDataURL().split(',')[1];
    },{svg,n});
    const png = Buffer.from(data,'base64');
    const k=6+i*16;
    head[k]=head[k+1]=n%256; head[k+4]=1; head[k+6]=32;
    head.writeUInt32LE(png.length,k+8);
    head.writeUInt32LE(offset,k+12);
    offset+=png.length;
    parts.push(png);
  }
  writeFileSync('../apps/space-tome/view/picker/SpaceColor.ico',Buffer.concat(parts));
} finally {await browser.close();}
