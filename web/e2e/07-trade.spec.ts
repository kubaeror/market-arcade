import { expect, test, waitForRouteReady, waitForToast } from './helpers'

test.describe('Trade 1:1 CS.MONEY workspace', () => {
  test('filters, sorts, saves filters and settles a below-Steam trade', async ({ ctx }) => {
    await ctx.createTrader({
      vaultCents: 100_000,
      items: [{ sku: 'sticker-10498_stack', quantity: 3 }],
      goto: '/trade',
    })
    const { page } = ctx
    await waitForRouteReady(page)
    await expect(page.getByRole('heading', { name: 'Trade', level: 1 })).toBeVisible()
    await expect(page.getByTestId('trade-workspace-grid')).toBeVisible()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

    // Filters live in the accessible drawer opened from the header trigger.
    const filtersTrigger = page.getByRole('button', { name: /^Filters/ })
    await filtersTrigger.click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Trade filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('trade-filter-sidebar')).toBeVisible()
    await expect(page.getByLabel('Sort trade items')).toBeVisible()

    // Only below Steam + sort + URL sync.
    await page.getByRole('button', { name: 'Only below Steam' }).click()
    await expect(page).toHaveURL(/only_below_steam=1/)
    await page.getByLabel('Sort trade items').selectOption('below_steam')
    await expect(page).toHaveURL(/sort=below_steam/)
    await page.getByLabel('Sort trade items').selectOption('price_asc')
    await expect(page).toHaveURL(/sort=price_asc/)
    await page.getByRole('button', { name: 'Under $5' }).click()
    await expect(page).toHaveURL(/max_price_cents=500/)

    // Saved filter save/apply/reset.
    await page.getByLabel('Saved filter name').fill('E2E below steam')
    await page.getByRole('button', { name: 'Save current' }).click()
    await expect(page.getByLabel('Saved filters')).toContainText('E2E below steam')
    await page.getByLabel('Saved filters').selectOption('preset_knives')
    await page.getByRole('button', { name: 'Apply' }).click()
    await expect(page).toHaveURL(/category=knives/)

    // Reset filters to under $5 below-Steam and select a card + your item.
    await page.getByRole('button', { name: 'Reset', exact: true }).first().click()
    await expect(page).not.toHaveURL(/category=knives/)
    await page.getByRole('button', { name: 'Only below Steam' }).click()
    await page.getByRole('button', { name: 'Under $5' }).click()
    await expect(page).toHaveURL(/max_price_cents=500/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()

    // Partner change resets the offer state; switch back to the Trade Desk.
    await page.getByLabel('Trade partner').selectOption('bot_collector')
    await expect(page).toHaveURL(/partner=bot_collector/)
    await page.getByLabel('Trade partner').selectOption('trade_desk')
    await expect(page).not.toHaveURL(/partner=/)

    await page.getByLabel('Search Trade inventory').fill('IEM (Foil)')
    await expect(page).toHaveURL(/search=IEM/)
    const siteCard = page
      .getByTestId('trade-grid')
      .getByTestId('trade-item-card')
      .filter({ hasText: 'Sticker | IEM (Foil) | Cologne 2026' })
      .filter({ has: page.locator('button[aria-pressed]:not([disabled])') })
      .first()
    await expect(siteCard).toBeVisible()
    await siteCard.locator('button[aria-pressed]').first().click()
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .first()
    if (await inventoryCard.isVisible().catch(() => false)) {
      await inventoryCard.locator('button[aria-pressed]').first().click()
    }
    // Unequal trade counters, then Auto-cover uses the server top-up amount.
    await expect(page.getByText('Partner will counter')).toBeVisible()
    await expect(page.getByTestId('offer-you-receive')).not.toHaveText('…')
    await expect(page.getByTestId('offer-balance-after')).not.toHaveText('…')
    await page.getByRole('button', { name: /Auto-cover from Vault balance/ }).click()
    await expect(page.getByText('Partner will accept')).toBeVisible()
    const offerBar = page.getByTestId('trade-offer-bar')
    const tradeButton = offerBar.getByRole('button', { name: 'Trade', exact: true })
    await expect(tradeButton).toBeEnabled()
    await tradeButton.click()
    const confirm = page.getByRole('dialog', { name: /Confirm trade with/ })
    await expect(confirm).toBeVisible()
    await expect(confirm).toContainText('Vault Balance after')
    const [response] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/exchange/offers') && res.request().method() === 'POST',
      ),
      confirm.getByRole('button', { name: 'Confirm trade' }).click(),
    ])
    expect(response.ok()).toBeTruthy()
    await waitForToast(page, /Trade accepted|Offer sent|Partner countered|Trade declined/i)
    await expect(page.getByRole('link', { name: 'View offers' }).first()).toBeVisible()

    // Mobile: Your inventory and filters open as accessible drawers.
    await page.setViewportSize({ width: 390, height: 844 })
    await page.getByRole('button', { name: /Your inventory/ }).click()
    await expect(page.getByRole('dialog', { name: 'Your inventory' })).toBeVisible()
    await page.keyboard.press('Escape')
    await page.getByRole('button', { name: /^Filters/ }).click()
    await expect(page.getByRole('dialog', { name: 'Trade filters' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Trade filters' })).toBeHidden()
  })
})

test.describe('Trade+ extras', () => {
  test('suggestions, inspect, bulk select, locks and favorites', async ({ ctx }) => {
    await ctx.createTrader({
      vaultCents: 100_000,
      items: [{ sku: 'sticker-34_stack', quantity: 3 }],
      goto: '/trade',
    })
    const { page } = ctx
    await waitForRouteReady(page)
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

    // Lock filters + ending soon window + ending_soon sort sync URL/API.
    const filtersTrigger = page.getByRole('button', { name: /^Filters/ })
    await filtersTrigger.click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Trade filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('trade-filter-sidebar')).toBeVisible()
    await page.getByRole('button', { name: 'Locked on Vault/Trade', exact: true }).click()
    await expect(page).toHaveURL(/lock=locked/)
    await page.getByRole('button', { name: 'Ending soon', exact: true }).click()
    await expect(page).toHaveURL(/lock=ending_soon/)
    await page.getByLabel('Ending soon window').selectOption('21600000')
    await expect(page).toHaveURL(/ending_within_ms=21600000/)
    await page.getByLabel('Sort trade items').selectOption('ending_soon')
    await expect(page).toHaveURL(/sort=ending_soon/)
    await page.getByRole('button', { name: 'Reset', exact: true }).first().click()
    await expect(page).not.toHaveURL(/lock=/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()

    // Bulk select mode + server budget selection.
    await page.getByRole('button', { name: 'Bulk select' }).click()
    await expect(page.getByTestId('trade-card-checkbox').first()).toBeVisible()
    const [budgetResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/trade/select-budget') &&
          res.request().method() === 'POST',
      ),
      page.getByTestId('trade-bulk-bar').getByRole('button', { name: 'Select all within budget' }).click(),
    ])
    expect(budgetResponse.ok()).toBeTruthy()
    await expect(page.getByTestId('trade-bulk-bar')).toContainText('Last selection:')
    await expect(
      page.getByTestId('trade-grid').locator('button[aria-pressed="true"]').first(),
    ).toBeVisible()
    await page.getByTestId('trade-bulk-bar').getByRole('button', { name: 'Clear', exact: true }).click()

    // Favorites star persists to the server and filters the book.
    const star = page.getByTestId('trade-grid').getByRole('button', { name: /^Add .* to favorites$/ }).first()
    const [favResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/trade/favorites') &&
          res.request().method() === 'POST',
      ),
      star.click(),
    ])
    expect(favResponse.ok()).toBeTruthy()
    await expect(
      page.getByTestId('trade-grid').locator('button[aria-label$="favorites"][aria-pressed="true"]').first(),
    ).toBeVisible()
    await filtersTrigger.click()
    await expect(filtersDrawer).toBeVisible()
    await page.getByRole('checkbox', { name: /Favorites only/ }).click()
    await expect(page).toHaveURL(/favorites_only=1/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()
    await filtersTrigger.click()
    await page.getByRole('checkbox', { name: /Favorites only/ }).click()
    await expect(page).not.toHaveURL(/favorites_only=1/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()

    // Inspect modal opens from the zoom button, navigates with arrows and closes on Escape.
    const inspectButton = page.getByTestId('trade-grid').getByRole('button', { name: /^Inspect / }).first()
    await inspectButton.click()
    const inspectModal = page.getByRole('dialog').filter({ has: page.getByTestId('trade-inspect-modal') })
    await expect(inspectModal).toBeVisible()
    await expect(
      inspectModal.getByTestId('trade-inspect-float-bar').or(inspectModal.getByText(/No individual float/)),
    ).toBeVisible()
    await expect(inspectModal.getByText('Stickers', { exact: true })).toBeVisible()
    await page.keyboard.press('ArrowRight')
    await expect(inspectModal).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(inspectModal).toBeHidden()

    // Server-priced suggestions panel and one-click Apply.
    const [suggestResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/trade/suggest') &&
          res.request().method() === 'POST',
      ),
      page
        .getByTestId('trade-inventory-panel')
        .getByTestId('trade-item-card')
        .first()
        .locator('button[aria-pressed]')
        .first()
        .click(),
    ])
    expect(suggestResponse.ok()).toBeTruthy()
    const suggestionsPanel = page.getByTestId('trade-up-suggestions')
    await expect(suggestionsPanel).toContainText('What you can get')
    const applyButton = suggestionsPanel.getByRole('button', { name: /^Apply / }).first()
    await expect(applyButton).toBeVisible()
    await applyButton.click()
    await expect(page.getByTestId('trade-grid').locator('button[aria-pressed="true"]').first()).toBeVisible()
  })

  test('Sticker Boom hub shows live boom wave, movers and trade CTAs', async ({ ctx }) => {
    await ctx.createTrader({ vaultCents: 10_000, goto: '/sticker-boom' })
    const { page } = ctx
    await waitForRouteReady(page)
    await expect(page.getByRole('heading', { name: 'Sticker Boom', level: 1 })).toBeVisible()
    await expect(page.getByRole('link', { name: /Trade stickers below Steam/ })).toHaveAttribute(
      'href',
      '/trade?category=stickers&only_below_steam=1',
    )
    await expect(page.getByRole('heading', { name: /Active & upcoming booms/ })).toBeVisible()
    await expect(page.getByRole('heading', { name: /Top gainers/ })).toBeVisible()
    await expect(page.getByRole('heading', { name: /Past booms/ })).toBeVisible()
  })
})
