import AxeBuilder from '@axe-core/playwright'

import { expect, gotoShell, test, waitForRouteReady } from './helpers'

const BANANA_SKU = 'sticker-34_stack'

test.describe('Cross-browser smoke matrix', () => {
  test('profile onboarding, market search, detail and axe checks', async ({ ctx }) => {
    const { page } = ctx
    const trader = await ctx.createTrader({
      marketCents: 50_000,
      vaultCents: 50_000,
      onboarding: true,
      goto: '',
    })
    await page.goto('/market')
    const onboarding = page.getByRole('dialog', { name: 'Welcome to VAULT730 onboarding' })
    await expect(onboarding).toBeVisible()
    await onboarding.getByRole('button', { name: 'Start trading' }).click()
    await expect(onboarding).toBeHidden()
    await expect(page.getByRole('heading', { name: 'Best prices. Instant delivery' })).toBeVisible()
    await expect(page.getByRole('button', { name: new RegExp(`Profile menu for ${trader.name}`) })).toBeVisible()

    const search = page.getByPlaceholder('Search skins, cases, collections…').first()
    await search.fill('Sticker | Banana')
    await expect(page).toHaveURL(/search=Sticker/)
    const card = page.locator(`[data-testid="market-card"][data-sku="${BANANA_SKU}"]`).first()
    await expect(card).toBeVisible()

    await page.goto(`/market/${BANANA_SKU}`)
    await expect(page.getByRole('heading', { name: /Sticker \| Banana/ }).first()).toBeVisible()
    await expect(page.getByTestId('order-ticket')).toBeVisible()
    await waitForRouteReady(page)

    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
      .analyze()
    const serious = results.violations
      .filter((violation) => violation.impact === 'critical' || violation.impact === 'serious')
      .map((violation) => `${violation.id} (${violation.impact}) ×${violation.nodes.length}`)
    expect(serious, `Serious/critical axe violations: ${serious.join(', ')}`).toEqual([])
  })

  test('vault, inventory, trade and mobile navigation render with seeded items', async ({ ctx }) => {
    const { page } = ctx
    const trader = await ctx.createTrader({
      marketCents: 50_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 3, costBasisCents: 60 }],
      goto: '/vault',
    })
    await expect(page.getByRole('heading', { name: 'VAULT730' }).first()).toBeVisible()
    await expect(page.getByTestId('vault-card').first()).toBeVisible()

    await gotoShell(page, '/inventory')
    await expect(page.getByRole('heading', { name: 'Inventory', exact: true })).toBeVisible()
    await expect(
      page.locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`).first(),
    ).toBeVisible()

    await gotoShell(page, '/trade')
    await expect(page.getByRole('heading', { name: 'Trade', level: 1 })).toBeVisible()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()
    await expect(page.getByTestId('trade-offer-bar')).toBeVisible()

    await gotoShell(page, `/office/public/${trader.id}`)
    await expect(page.getByRole('heading', { name: `${trader.name}'s office` })).toBeVisible()
    await expect(page.getByTestId('public-profile-showcase')).toBeVisible()

    await page.setViewportSize({ width: 390, height: 844 })
    await gotoShell(page, '/market')
    const menuButton = page.getByRole('button', { name: 'Open navigation menu' })
    await expect(menuButton).toBeVisible()
    await menuButton.click()
    const mobileNav = page.getByRole('dialog').filter({ hasText: 'Navigate the storefront and trading venue' })
    await expect(mobileNav).toBeVisible()
    await mobileNav.getByRole('link', { name: 'Quests' }).click()
    await expect(page).toHaveURL(/\/quests$/)
    await expect(mobileNav).toBeHidden()
  })
})
