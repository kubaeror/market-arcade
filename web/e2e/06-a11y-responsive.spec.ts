import AxeBuilder from '@axe-core/playwright'

import {
  expect,
  expectNoHorizontalOverflow,
  gotoShell,
  test,
  waitForRouteReady,
} from './helpers'

const BANANA_SKU = 'sticker-34_stack'

test.describe('Accessibility, keyboard and responsive layout', () => {
  test('key routes pass automated axe checks without critical/serious violations', async ({ ctx }) => {
    test.setTimeout(180_000)
    await ctx.createTrader({
      marketCents: 50_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5 }],
    })
    const { page } = ctx
    // Respect reduced motion so fade-in animations finish instantly; scanning
    // mid-animation produces false contrast failures on translucent ancestors.
    await page.emulateMedia({ reducedMotion: 'reduce' })
    const routes = ['/market', '/vault', '/inventory', '/trade', '/exchange', '/quests', '/news', '/sticker-boom', '/portfolio', '/armory', '/credit']
    const serious: string[] = []
    const critical: string[] = []
    for (const route of routes) {
      await gotoShell(page, route)
      await waitForRouteReady(page)
      const results = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
        .analyze()
      for (const violation of results.violations) {
        const entry = `${route} · ${violation.id} (${violation.impact}) ×${violation.nodes.length}: ${violation.nodes
          .slice(0, 2)
          .map((node) => node.target.join(' '))
          .join(' | ')}`
        if (violation.impact === 'critical') {
          critical.push(entry)
        } else if (violation.impact === 'serious') {
          serious.push(entry)
        }
      }
    }
    if (critical.length > 0 || serious.length > 0) {
      console.log('AXE_FINDINGS\n' + [...critical, ...serious].join('\n'))
    }
    expect(critical, `Critical axe violations:\n${critical.join('\n')}`).toEqual([])
    expect(serious, `Serious axe violations:\n${serious.join('\n')}`).toEqual([])
  })

  test('dialog scroll locking, focus restoration, keyboard palette and mobile navigation', async ({ ctx }) => {
    await ctx.createTrader({ goto: '/market' })
    const { page } = ctx

    // Vault cart drawer locks body scroll, traps focus, closes on Escape and returns focus.
    const cartButton = page.getByRole('button', { name: /Open VAULT730 cart/ })
    await cartButton.focus()
    await cartButton.click()
    const cartDrawer = page.getByRole('dialog', { name: /VAULT730 cart/ })
    await expect(cartDrawer).toBeVisible()
    expect(await page.evaluate(() => document.body.style.overflow)).toBe('hidden')
    await page.keyboard.press('Escape')
    await expect(cartDrawer).toBeHidden()
    expect(await page.evaluate(() => document.body.style.overflow)).not.toBe('hidden')
    await expect(cartButton).toBeFocused()

    // Command palette: Ctrl+K opens, keyboard Enter triggers an action (Redeem code).
    await page.keyboard.press('Control+k')
    const palette = page.getByRole('dialog', { name: 'Command palette' })
    await expect(palette).toBeVisible()
    const paletteInput = palette.getByRole('combobox', { name: 'Command palette search' })
    await expect(paletteInput).toBeFocused()
    await paletteInput.fill('Redeem code')
    await expect(palette.getByRole('option', { name: /Redeem code/ }).first()).toBeVisible()
    await paletteInput.press('Enter')
    await expect(page.getByRole('dialog', { name: 'Redeem code' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Redeem code' })).toBeHidden()

    // Mobile navigation drawer at 390px.
    await page.setViewportSize({ width: 390, height: 844 })
    const menuButton = page.getByRole('button', { name: 'Open navigation menu' })
    await expect(menuButton).toBeVisible()
    await menuButton.click()
    const mobileNav = page.getByRole('dialog').filter({ hasText: 'Navigate the storefront and trading venue' })
    await expect(mobileNav).toBeVisible()
    await expect(mobileNav.getByRole('link', { name: 'Quests' })).toBeVisible()
    await mobileNav.getByRole('link', { name: 'Quests' }).click()
    await expect(page).toHaveURL(/\/quests$/)
    await expect(mobileNav).toBeHidden()
  })

  test('has no horizontal overflow at 360–1680px across key pages', async ({ ctx }) => {
    test.setTimeout(180_000)
    await ctx.createTrader({
      marketCents: 50_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5 }],
    })
    const { page } = ctx

    const allRoutes = [
      '/market',
      '/vault',
      '/inventory',
      '/inventory/containers',
      '/trade',
      '/sticker-boom',
      '/exchange',
      '/quests',
      '/network',
      '/armory',
      '/predictions',
      '/credit',
      '/office',
      '/news',
      '/portfolio',
      '/screener',
      '/journal',
      '/replay',
      '/trade-up',
      '/operator',
    ]
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await page.setViewportSize({ width: 360, height: 800 })
    for (const route of allRoutes) {
      await gotoShell(page, route)
      await waitForRouteReady(page)
      await expectNoHorizontalOverflow(page, `${route} @ 360px`)
    }

    const keyRoutes = ['/market', '/vault', '/trade', '/sticker-boom', '/exchange', '/quests', '/news', '/portfolio']
    for (const width of [390, 768, 1024, 1280, 1440, 1680]) {
      await page.setViewportSize({ width, height: 900 })
      for (const route of keyRoutes) {
        await gotoShell(page, route)
        await waitForRouteReady(page)
        await expectNoHorizontalOverflow(page, `${route} @ ${width}px`)
      }
    }
  })
})
