import { chromium } from '@playwright/test'
const [,, out, theme='dark', sel='.player-bar', scroll='0'] = process.argv
const b = await chromium.launch({ executablePath: process.env.CHROME })
const p = await (await b.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 })).newPage()
await p.goto('http://127.0.0.1:5173'); if (theme==='light') { await p.evaluate(()=>localStorage.setItem('melo.colorTheme','light')); await p.reload() }
await p.waitForTimeout(800)
await p.locator('.content-scroll').evaluate((e,s)=>{e.scrollTop=Number(s)}, scroll)
if (process.env.STRIPES) await p.addStyleTag({ content: '.content-scroll{background:repeating-linear-gradient(100deg,#ff5a36 0 26px,#2440ff 26px 52px,#14d3a0 52px 78px) !important}' }); await p.waitForTimeout(500)
const box = await p.locator(sel).first().boundingBox()
await p.screenshot({ path: out, clip: { x: box.x-30, y: box.y-30, width: box.width+60, height: box.height+60 } })
await b.close()
