// Visual capture helper: node scripts/shots.mjs <outDir> [baseUrl]
import { chromium } from '@playwright/test'
import { mkdirSync } from 'node:fs'

const out = process.argv[2] || '/tmp/shots'
const base = process.argv[3] || 'http://127.0.0.1:5173'
mkdirSync(out, { recursive: true })
const browser = await chromium.launch({ executablePath: process.env.CHROME })
async function session(theme, size = { width: 1440, height: 900 }) {
  const ctx = await browser.newContext({ viewport: size, deviceScaleFactor: 1 })
  const page = await ctx.newPage()
  page.on('pageerror', e => console.error('pageerror', e.message))
  await page.goto(base)
  if (theme === 'light') await page.evaluate(() => localStorage.setItem('melo.colorTheme', 'light'))
  await page.reload()
  await page.waitForTimeout(900)
  return { ctx, page }
}
async function shot(page, name) { await page.waitForTimeout(700); await page.screenshot({ path: `${out}/${name}.png` }); console.log('saved', name) }
async function nav(page, label) { await page.getByRole('navigation', { name: /主导航/ }).getByRole('button', { name: label }).click() }

for (const theme of ['dark', 'light']) {
  const { ctx, page } = await session(theme)
  await shot(page, `home-${theme}`)
  await nav(page, '搜索'); await shot(page, `search-${theme}`)
  await nav(page, '曲库'); await shot(page, `library-${theme}`)
  await nav(page, '账号'); await shot(page, `accounts-${theme}`)
  await nav(page, '首页')
  await page.getByRole('button', { name: '展开正在播放' }).click(); await shot(page, `nowplaying-${theme}`)
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: '播放队列' }).click(); await shot(page, `queue-${theme}`)
  await page.keyboard.press('Escape')
  if (theme === 'dark') { await page.getByRole('button', { name: '外观设置' }).click(); await shot(page, `appearance-${theme}`); await page.keyboard.press('Escape') }
  await ctx.close()
}
{
  const { ctx, page } = await session('dark', { width: 960, height: 640 })
  await shot(page, 'home-compact-dark')
  await ctx.close()
}
{
  const { ctx, page } = await session('dark')
  await page.getByRole('button', { name: '纯色模式' }).click()
  await shot(page, 'home-solid-dark')
  await page.getByRole('button', { name: '纯色模式' }).click()
  await nav(page, '曲库')
  await page.locator('.content-scroll').evaluate(e => { e.scrollTop = 120 })
  await page.waitForTimeout(400)
  const box = await page.locator('.player-bar').boundingBox()
  const ctx2 = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 })
  await ctx.close()
  const zoom = await ctx2.newPage()
  await zoom.goto(base); await zoom.waitForTimeout(900)
  await zoom.addStyleTag({ content: '.content-scroll{background:repeating-linear-gradient(100deg,#ff5a36 0 26px,#2440ff 26px 52px,#14d3a0 52px 78px)}' })
  await zoom.waitForTimeout(600)
  await zoom.screenshot({ path: `${out}/lens-capsule-detail.png`, clip: { x: box.x - 24, y: box.y - 24, width: box.width + 48, height: box.height + 48 } })
  const side = await zoom.locator('.sidebar-panel').boundingBox()
  await zoom.screenshot({ path: `${out}/lens-sidebar-detail.png`, clip: { x: 0, y: 0, width: side.x + side.width + 24, height: 420 } })
  console.log('saved lens details')
  await ctx2.close()
}
await browser.close()
