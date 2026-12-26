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
    const siteBook = await ctx.get<{
      items: Array<{
        sku: string
        name: string
        kind: string
        partner_value_cents: number
        locked: boolean
        locked_non_market?: boolean
      }>
    }>(
      '/api/exchange/trade/items?partner=trade_desk&max_price_cents=500&only_below_steam=true&per_page=60',
    )
    const giveSku = 'sticker-10498_stack'
    const stackCandidates = siteBook.items.filter(
      (item) => item.kind === 'stack' && !item.locked && !item.locked_non_market,
    )
    let siteTarget = stackCandidates[0]
    let giveQty = 1
    let foundCounterCandidate = false
    for (const candidate of stackCandidates) {
      const quote = await ctx.post<{ give_lines: Array<{ partner_value_cents: number }> }>(
        '/api/exchange/preview',
        {
          partner_id: 'trade_desk',
          give_instances: [],
          give_stacks: [{ sku: giveSku, qty: 1 }],
          receive_instances: [],
          receive_stacks: [{ sku: candidate.sku, qty: 1 }],
          profile_topup_cents: 0,
          partner_topup_cents: 0,
          message: '',
        },
      )
      const giveUnit = quote.give_lines[0]?.partner_value_cents ?? 0
      const required = Math.floor((candidate.partner_value_cents * 10100) / 10000)
      const maxShortfall = Math.floor((candidate.partner_value_cents * 2500) / 10000)
      for (let qty = 1; qty <= 3; qty++) {
        const receives = giveUnit * qty
        if (receives < required && required - receives <= maxShortfall) {
          siteTarget = candidate
          giveQty = qty
          foundCounterCandidate = true
          break
        }
      }
      if (foundCounterCandidate) {
        break
      }
    }
    expect(
      foundCounterCandidate,
      'expected a below-Steam stack whose counter falls within Auto-cover range',
    ).toBeTruthy()
    if (!siteTarget || !foundCounterCandidate) {
      return
    }
    await expect(page.getByRole('heading', { name: 'Trade', level: 1 })).toBeVisible()
    await expect(page.getByTestId('trade-workspace-grid')).toBeVisible()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

    // Sort lives in the results toolbar; URL sync works before opening filters.
    await expect(page.getByLabel('Sort trade items')).toBeVisible()
    await page.getByLabel('Sort trade items').selectOption('below_steam')
    await expect(page).toHaveURL(/sort=below_steam/)
    await page.getByLabel('Sort trade items').selectOption('price_asc')
    await expect(page).toHaveURL(/sort=price_asc/)

    // Filters live in the accessible drawer opened from the header trigger.
    const filtersTrigger = page.getByRole('button', { name: /^Filters/ })
    await filtersTrigger.click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Trade filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('trade-filter-sidebar')).toBeVisible()

    // Only below Steam + price cap + URL sync.
    await filtersDrawer.getByRole('checkbox', { name: /Only below Steam/ }).click()
    await expect(page).toHaveURL(/only_below_steam=1/)
    await filtersDrawer.getByRole('button', { name: 'Under $5' }).click()
    await expect(page).toHaveURL(/max_price_cents=500/)

    // Saved filter save/apply/reset.
    await filtersDrawer.getByLabel('Saved filter name').fill('E2E below steam')
    await filtersDrawer.getByRole('button', { name: 'Save current' }).click()
    await expect(filtersDrawer.getByLabel('Saved filters')).toContainText('E2E below steam')
    await filtersDrawer.getByLabel('Saved filters').selectOption('preset_knives')
    await filtersDrawer.getByRole('button', { name: 'Apply' }).click()
    await expect(page).toHaveURL(/category=knives/)

    // Reset filters to under $5 below-Steam and select a card + your item.
    await filtersDrawer.getByRole('button', { name: 'Reset', exact: true }).first().click()
    await expect(page).not.toHaveURL(/category=knives/)
    await filtersDrawer.getByRole('checkbox', { name: /Only below Steam/ }).click()
    await filtersDrawer.getByRole('button', { name: 'Under $5' }).click()
    await expect(page).toHaveURL(/max_price_cents=500/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()

    // Partner change resets the offer state; switch back to the Trade Desk.
    await page.getByLabel('Trade partner').selectOption('bot_collector')
    await expect(page).toHaveURL(/partner=bot_collector/)
    await page.getByLabel('Trade partner').selectOption('trade_desk')
    await expect(page).not.toHaveURL(/partner=/)

    // Search lives in the filter drawer too; keep the URL sync assertions.
    await filtersTrigger.click()
    await expect(filtersDrawer).toBeVisible()
    await filtersDrawer.getByLabel('Search Trade inventory').fill(siteTarget.sku)
    await expect(page).toHaveURL(new RegExp(`search=${encodeURIComponent(siteTarget.sku)}`))
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    const siteCard = page
      .getByTestId('trade-grid')
      .locator(`[data-testid="trade-item-card"][data-sku="${siteTarget.sku}"]`)
      .filter({ has: page.locator('button[aria-pressed]:not([disabled])') })
      .first()
    await expect(siteCard).toBeVisible()
    await expect(siteCard).toContainText(siteTarget.name)
    await siteCard.locator('button[aria-pressed]').first().click()
    const siteQty = siteCard.getByRole('textbox', { name: /quantity$/i })
    await siteQty.fill('1')
    await siteQty.blur()
    await expect(siteCard.getByTestId('trade-selected-qty')).toContainText('Selected 1 of ')
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .first()
    if (await inventoryCard.isVisible().catch(() => false)) {
      await inventoryCard.locator('button[aria-pressed]').first().click()
      await expect(inventoryCard.getByTestId('trade-selected-qty')).toContainText('Selected 3 of 3')
      const giveQtyInput = inventoryCard.getByRole('textbox', { name: /quantity$/i })
      await giveQtyInput.fill(String(giveQty))
      await giveQtyInput.blur()
      await expect(inventoryCard.getByTestId('trade-selected-qty')).toContainText(
        `Selected ${giveQty} of 3`,
      )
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
    await filtersDrawer.getByRole('button', { name: 'Locked on Vault/Trade', exact: true }).click()
    await expect(page).toHaveURL(/lock=locked/)
    await filtersDrawer.getByRole('button', { name: 'Ending soon', exact: true }).click()
    await expect(page).toHaveURL(/lock=ending_soon/)
    await filtersDrawer.getByLabel('Ending soon window').selectOption('21600000')
    await expect(page).toHaveURL(/ending_within_ms=21600000/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    await page.getByLabel('Sort trade items').selectOption('ending_soon')
    await expect(page).toHaveURL(/sort=ending_soon/)
    await filtersTrigger.click()
    await expect(filtersDrawer).toBeVisible()
    await filtersDrawer.getByRole('button', { name: 'Reset', exact: true }).first().click()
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
    await filtersDrawer.getByRole('checkbox', { name: /Favorites only/ }).click()
    await expect(page).toHaveURL(/favorites_only=1/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()
    await filtersTrigger.click()
    await filtersDrawer.getByRole('checkbox', { name: /Favorites only/ }).click()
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
