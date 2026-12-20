import {chromium} from 'playwright-core'
import {readFileSync,writeFileSync} from 'node:fs'

// Run from the repository root with Edge and playwright-core available.
const svg=readFileSync('brand/watching-dot.svg','utf8')
const browser=await chromium.launch({channel:'msedge'})
try {
  const page=await browser.newPage()
  const sizes=[16,24,32,48,64,128,256]
  const header=Buffer.alloc(6+sizes.length*16)
  header.writeUInt16LE(1,2)
  header.writeUInt16LE(sizes.length,4)
  const images=[]
  let offset=header.length
  for(const [index,n] of sizes.entries()){
    await page.setViewportSize({width:n,height:n})
    await page.setContent('<style>body{margin:0}</style>'+svg)
    const image=await page.screenshot()
    const entry=6+index*16
    header[entry]=header[entry+1]=n%256
    header.writeUInt16LE(1,entry+4)
    header.writeUInt16LE(32,entry+6)
    header.writeUInt32LE(image.length,entry+8)
    header.writeUInt32LE(offset,entry+12)
    images.push(image)
    offset+=image.length
  }
  writeFileSync('brand/watching-dot.ico',Buffer.concat([header,...images]))
} finally {await browser.close()}
