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
    const routes = [
      '/market',
      '/vault',
      '/inventory',
      '/trade',
      '/exchange',
      '/quests',
      '/news',
      '/sticker-boom',
      '/portfolio',
      '/armory',
      '/credit',
      '/office',
      '/operator',
      '/journal',
      '/replay',
      '/trade-up',
      '/predictions',
      '/hall-of-fame',
      '/collections',
      '/screener',
      '/network',
    ]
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

  test('keyboard navigation works for Portfolio tabs and mobile filter drawers', async ({ ctx }) => {
    await ctx.createTrader({
      marketCents: 50_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5 }],
      goto: '/portfolio',
    })
    const { page } = ctx
    await waitForRouteReady(page)

    // Portfolio segmented tabs expose roving focus with Arrow/Home/End keys.
    const tablist = page.getByRole('tablist', { name: 'Portfolio sections' })
    await expect(tablist).toBeVisible()
    const overview = tablist.getByRole('tab', { name: 'Overview' })
    await overview.focus()
    await page.keyboard.press('ArrowRight')
    const leaderboard = tablist.getByRole('tab', { name: 'Leaderboard' })
    await expect(leaderboard).toBeFocused()
    await expect(leaderboard).toHaveAttribute('aria-selected', 'true')
    await expect(page).toHaveURL(/tab=leaderboard/)
    await page.keyboard.press('Home')
    await expect(overview).toBeFocused()

    // Mobile filter bottom sheets trap Tab focus, close on Escape and restore focus.
    await page.setViewportSize({ width: 390, height: 844 })
    for (const route of ['/market', '/vault', '/trade']) {
      await gotoShell(page, route)
      await waitForRouteReady(page)
      const trigger = page.getByRole('button', { name: /^Filters/ }).first()
      await trigger.focus()
      await trigger.click()
      const drawer = page.getByRole('dialog', { name: /filters/i })
      await expect(drawer).toBeVisible()
      for (const key of ['Tab', 'Tab', 'Tab', 'Shift+Tab']) {
        await page.keyboard.press(key)
        expect(
          await drawer.evaluate((node) => node.contains(document.activeElement)),
        ).toBe(true)
      }
      await page.keyboard.press('Escape')
      await expect(drawer).toBeHidden()
      await expect(trigger).toBeFocused()
    }
  })

  test('shows search at 1280px, mobile balances at 390px and a compact Trade offer bar', async ({ ctx }) => {
    test.setTimeout(180_000)
    await ctx.createTrader({
      marketCents: 50_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5 }],
      goto: '/market',
    })
    const { page } = ctx
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await waitForRouteReady(page)

    // Command palette entry is visible in the 1280–1535 gap where primary nav is shown.
    await page.setViewportSize({ width: 1280, height: 900 })
    await gotoShell(page, '/market')
    await waitForRouteReady(page)
    await expect(page.getByRole('button', { name: 'Open command palette' })).toBeVisible()
    await expect(page.locator('[data-tour="balances"]')).toBeVisible()
    await expect(page.getByTestId('market-card').first()).toBeInViewport()

    // Market/Vault keep the catalog above deal shelves within the first viewport.
    await gotoShell(page, '/vault')
    await waitForRouteReady(page)
    await expect(page.getByTestId('vault-card').first()).toBeInViewport()

    // Below md the balance pills collapse, so the mobile drawer exposes Market/Vault balances.
    await page.setViewportSize({ width: 390, height: 844 })
    const menuButton = page.getByRole('button', { name: 'Open navigation menu' })
    await expect(menuButton).toBeVisible()
    await menuButton.click()
    const mobileNav = page.getByRole('dialog').filter({
      hasText: 'Navigate the storefront and trading venue',
    })
    const mobileBalances = mobileNav.getByTestId('mobile-balances')
    await expect(mobileBalances).toBeVisible()
    await expect(mobileBalances).toContainText('Market Balance')
    await expect(mobileBalances).toContainText('Vault Balance')
    await expect(mobileBalances).toContainText(/\$\d[\d,]*\.\d{2}/)
    await page.keyboard.press('Escape')
    await expect(mobileNav).toBeHidden()

    // Trade's mobile offer bar stays compact with status and collapsible terms,
    // and results remain fully visible below it while sticky.
    await gotoShell(page, '/trade')
    await waitForRouteReady(page)
    const offerBar = page.getByTestId('trade-offer-bar')
    await expect(offerBar).toBeVisible()
    const viewport = page.viewportSize()
    expect(viewport).not.toBeNull()
    const statusStrip = page.getByTestId('trade-offer-status')
    await expect(statusStrip).toBeVisible()
    await expect(statusStrip).toContainText('Add items or a Vault top-up to start an offer.')
    const barBox = await offerBar.boundingBox()
    expect(barBox).not.toBeNull()
    expect(barBox!.height).toBeLessThanOrEqual(viewport!.height * 0.35)
    // Expanding the optional mobile terms remains bounded and readable.
    const termsToggle = offerBar.getByRole('button', { name: 'Terms' })
    await termsToggle.click()
    await expect(termsToggle).toHaveAttribute('aria-expanded', 'true')
    await expect(page.locator('#trade-offer-terms')).toBeVisible()
    const expandedBox = await offerBar.boundingBox()
    expect(expandedBox).not.toBeNull()
    expect(expandedBox!.height).toBeLessThanOrEqual(viewport!.height * 0.6)
    await offerBar.getByRole('button', { name: 'Hide terms' }).click()
    await expect(termsToggle).toHaveAttribute('aria-expanded', 'false')
    const grid = page.getByTestId('trade-grid')
    await expect(grid.getByTestId('trade-item-card').first()).toBeVisible()
    await page.evaluate(() => window.scrollTo(0, 500))
    await page.evaluate(
      () =>
        new Promise<void>((resolve) => {
          window.requestAnimationFrame(() => window.requestAnimationFrame(() => resolve()))
        }),
    )
    const barAfter = await offerBar.boundingBox()
    expect(barAfter).not.toBeNull()
    expect(barAfter!.height).toBeLessThanOrEqual(viewport!.height * 0.35)
    await expect(statusStrip).toBeVisible()
    const visibleCards = await grid.getByTestId('trade-item-card').evaluateAll((nodes) =>
      nodes.slice(0, 24).map((node) => {
        const rect = node.getBoundingClientRect()
        return { top: rect.top, bottom: rect.bottom }
      }),
    )
    expect(
      visibleCards.some(
        (card) =>
          card.top >= barAfter!.y + barAfter!.height - 1 && card.bottom <= viewport!.height + 1,
      ),
    ).toBe(true)

    // On desktop the workspace renders two near-equal columns and filters open
    // from the always-visible trigger in the accessible drawer.
    await page.setViewportSize({ width: 1280, height: 900 })
    await gotoShell(page, '/trade')
    await waitForRouteReady(page)
    const workspaceGrid = page.getByTestId('trade-workspace-grid')
    await expect(workspaceGrid).toBeVisible()
    const inventoryColumn = workspaceGrid.locator(':scope > section[aria-label="Your inventory"]')
    const resultsColumn = workspaceGrid.locator(':scope > div').first()
    await expect(inventoryColumn).toBeVisible()
    await expect(resultsColumn).toBeVisible()
    const inventoryBox = await inventoryColumn.boundingBox()
    const resultsBox = await resultsColumn.boundingBox()
    expect(inventoryBox).not.toBeNull()
    expect(resultsBox).not.toBeNull()
    expect(Math.abs(inventoryBox!.width - resultsBox!.width)).toBeLessThanOrEqual(2)
    expect(inventoryBox!.x + inventoryBox!.width).toBeLessThanOrEqual(resultsBox!.x)
    await page.getByRole('button', { name: /^Filters/ }).click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Trade filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('trade-filter-sidebar')).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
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
