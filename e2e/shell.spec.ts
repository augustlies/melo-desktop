import { expect, test } from '@playwright/test'

test('home shell, glass control and persistent solid fallback', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.goto('/')
  await expect(page.getByRole('heading', { name: '让音乐，慢下来。' })).toBeVisible()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toHaveClass(/glass-play-button/)
  await expect(page.getByRole('button', { name: '关闭窗口' })).toBeDisabled()
  expect(await page.locator('.content-scroll [data-glisse-backdrop]').count()).toBe(0)
  await page.screenshot({ path: 'docs/screenshots/p0-home-glass.png' })

  await page.getByRole('button', { name: '纯色模式' }).click()
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'low')
  await expect(page.locator('.player-bar')).toHaveCSS('backdrop-filter', 'none')
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toHaveClass(/solid-play-button/)
  await page.getByRole('button', { name: '暂停', exact: true }).focus()
  await page.keyboard.press('Enter')
  await expect(page.getByRole('button', { name: '播放', exact: true })).toBeVisible()
  await page.screenshot({ path: 'docs/screenshots/p0-home-solid.png' })
  await page.reload()
  await expect(page.getByRole('button', { name: '纯色模式' })).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: '纯色模式' }).click()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toHaveClass(/glass-play-button/)
  expect(errors).toEqual([])
})

test('system reduced motion switches effects off and responds to changes', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto('/')
  await expect(page.getByRole('button', { name: '纯色模式' })).toBeDisabled()
  await expect(page.locator('.ambient-one')).toBeHidden()
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toHaveClass(/solid-play-button/)
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await expect(page.getByRole('button', { name: '纯色模式' })).toBeEnabled()
  await expect(page.locator('html')).toHaveAttribute('data-perf', 'normal')
})

test('floating player remains visible at the minimum native window size', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 600 })
  await page.goto('/')
  const player = await page.locator('.player-bar').boundingBox()
  expect(player).not.toBeNull()
  expect(player!.y + player!.height).toBeLessThanOrEqual(600)
  await expect(page.getByRole('button', { name: '暂停', exact: true })).toBeInViewport()
  const scroller = page.locator('.content-scroll')
  await scroller.evaluate(element => { element.scrollTop = element.scrollHeight })
  await expect(page.getByText('音乐库还在生长。')).toBeInViewport()
})
