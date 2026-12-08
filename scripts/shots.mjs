// Visual capture helper: node scripts/shots.mjs <outDir> [baseUrl]
// Captures the main screens plus 2x close-ups of the three glass surfaces.
import { chromium } from '@playwright/test'
import { mkdirSync } from 'node:fs'

const out = process.argv[2] || '/tmp/shots'
const base = process.argv[3] || 'http://127.0.0.1:5173'
mkdirSync(out, { recursive: true })
const browser = await chromium.launch({ executablePath: process.env.CHROME })

async function session(size = { width: 1440, height: 900 }, scale = 1) {
  const ctx = await browser.newContext({ viewport: size, deviceScaleFactor: scale })
  const page = await ctx.newPage()
  page.on('pageerror', e => console.error('pageerror', e.message))
  await page.goto(base)
  await page.evaluate(() => document.fonts.ready)
  await page.waitForTimeout(900)
  return { ctx, page }
}
async function shot(page, name, options = {}) {
  await page.waitForTimeout(600)
  await page.screenshot({ path: `${out}/${name}.png`, ...options })
  console.log('saved', name)
}
const nav = (page, label) => page.getByRole('navigation', { name: /主导航/ }).getByRole('button', { name: label }).click()
const scrollTo = async (page, top) => { await page.locator('.content-scroll').evaluate((e, y) => { e.scrollTop = y; e.dispatchEvent(new Event('scroll')) }, top); await page.waitForTimeout(500) }

{
  const { ctx, page } = await session()
  const fonts = await page.evaluate(() => [...document.fonts].filter(f => f.status === 'loaded').map(f => f.family))
  console.log('loaded fonts', JSON.stringify(fonts))
  await shot(page, 'home')
  await scrollTo(page, 260); await shot(page, 'home-scrolled')
  await nav(page, '曲库'); await scrollTo(page, 0); await shot(page, 'library')
  await nav(page, '搜索'); await shot(page, 'search')
  await nav(page, '账号'); await shot(page, 'accounts')
  await nav(page, '首页')
  await page.getByRole('button', { name: '展开正在播放' }).click(); await shot(page, 'nowplaying')
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: '播放队列' }).click(); await shot(page, 'queue')
  await page.keyboard.press('Escape')
  await page.keyboard.press('Control+,'); await shot(page, 'settings')
  await page.keyboard.press('Escape')
  await page.keyboard.press('Control+/'); await shot(page, 'keyboard')
  await page.keyboard.press('Escape')
  await ctx.close()
}
{
  const { ctx, page } = await session({ width: 960, height: 640 })
  await shot(page, 'home-compact')
  await scrollTo(page, 200); await shot(page, 'home-compact-scrolled')
  await ctx.close()
}
{
  const { ctx, page } = await session()
  await page.keyboard.press('Control+,')
  await page.getByRole('button', { name: '纯色模式' }).click()
  await page.getByRole('button', { name: '完成' }).click()
  await shot(page, 'home-solid')
  await page.evaluate(() => localStorage.removeItem('melo.appearance'))
  await ctx.close()
}
{
  // 2x close-ups of the three glass surfaces with artwork scrolled beneath.
  // Rendered with CSS zoom at DPR 1: headless Chromium mis-renders backdrop
  // blur at deviceScaleFactor 2 (sharp backdrop leaks through).
  const ctx = await browser.newContext({ viewport: { width: 2880, height: 1400 } })
  const page = await ctx.newPage()
  await page.addInitScript(() => document.addEventListener('DOMContentLoaded', () => { document.documentElement.style.zoom = '2' }))
  await page.goto(base); await page.evaluate(() => document.fonts.ready); await page.waitForTimeout(900)
  await page.addStyleTag({ content: '.app-shell{height:560px !important;min-height:0 !important} body{min-height:0 !important}' })
  await scrollTo(page, 0)
  const clip = async (selector, padX, padTop, padBottom = padTop) => {
    const box = await page.locator(selector).boundingBox()
    const x = Math.max(0, box.x - padX), y = Math.max(0, box.y - padTop)
    return { x, y, width: Math.min(2880 - x, box.width + padX * 2), height: Math.min(1400 - y, box.y - y + box.height + padBottom) }
  }
  await shot(page, 'glass-player-2x', { clip: await clip('.player-bar', 60, 90, 30) })
  await shot(page, 'glass-sidebar-2x', { clip: await clip('.sidebar-panel', 20, 20, 20) })
  await scrollTo(page, 300)
  await shot(page, 'glass-topbar-2x', { clip: { ...(await clip('.topbar', 0, 0, 0)), height: 300 } })
  await ctx.close()
}
await browser.close()
