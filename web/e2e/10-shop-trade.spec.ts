import {
  expect,
  expectNoHorizontalOverflow,
  test,
  waitForRouteReady,
  waitForToast,
} from './helpers'

interface ShopItem {
  sku: string
  name: string
  sale_cents: number
  normal_sale_cents: number
  stackable: boolean
  in_stock: boolean
  stock_units: number
  effective_available_units: number
  promo_ends_in_ms: number | null
  promo_remaining_qty: number | null
  promo_qty_limit: number | null
}

interface ShopPage {
  items: ShopItem[]
  total: number
}

test.describe('VAULT730 Shop trade mode', () => {
  test('opens shop from /trade, filters/search promo cards, previews top-up and executes a shop trade', async ({
    ctx,
  }) => {
    await ctx.createTrader({
      vaultCents: 10_000_000,
      items: [
        { sku: 'sticker-34_stack', quantity: 2 },
        { sku: 'key-1385_stack', quantity: 1 },
      ],
      goto: '',
    })
    const promoPage = await ctx.get<ShopPage>(
      '/api/exchange/shop/items?only_promo=true&in_stock=true&per_page=60',
    )
    const promo = promoPage.items.find(
      (item) => item.stackable && item.effective_available_units > 0 && item.sale_cents > 100,
    )
    expect(promo, 'expected a stackable in-stock promo item').toBeTruthy()
    if (!promo) {
      return
    }

    const { page } = ctx
    await page.goto('/trade')
    await waitForRouteReady(page)
    await expect(page.getByLabel('Trade partner')).toHaveValue('trade_desk')

    await page.getByLabel('Trade partner').selectOption('shop')
    await expect(page).toHaveURL(/partner=shop/)
    await waitForRouteReady(page)
    await expect(page.getByTestId('trade-inventory-panel')).toBeVisible()
    await expect(page.getByTestId('shop-toolbar-hint')).toBeVisible()
    await expect(page.getByTestId('shop-grid').getByTestId('shop-item-card').first()).toBeVisible()

    // Non-tradable keys stay hidden with the shared B guard note.
    await expect(page.getByRole('note')).toContainText(/1 non-tradable item hidden/i)
    await expect(page.getByTestId('trade-inventory-panel')).not.toContainText('CS20 Case Key')

    // Shop filters open in the accessible drawer from the header trigger.
    const filtersTrigger = page.getByRole('button', { name: /^Filters/ })
    await filtersTrigger.click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Shop filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('shop-filter-sidebar')).toBeVisible()

    // Promo-only filter syncs the URL and keeps promo cards visible.
    await filtersDrawer.getByRole('checkbox', { name: /On sale only/ }).click()
    await expect(page).toHaveURL(/only_promo=1/)
    await expect(page.getByTestId('shop-grid').getByTestId('shop-item-card').first()).toBeVisible()

    // Search the chosen promo SKU and wait for the catalog response deterministically.
    const search = filtersDrawer.getByLabel('Search VAULT730 Shop')
    const [searchResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().includes('/api/exchange/shop/items') &&
          res.url().includes(`search=${encodeURIComponent(promo.sku)}`) &&
          res.request().method() === 'GET',
      ),
      search.fill(promo.sku),
    ])
    expect(searchResponse.ok()).toBeTruthy()
    await waitForRouteReady(page)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    await page.getByLabel('Sort shop items').selectOption('price_asc')
    await expect(page).toHaveURL(/sort=price_asc/)
    await expect(page).toHaveURL(/partner=shop/)

    const card = page
      .getByTestId('shop-grid')
      .getByTestId('shop-item-card')
      .filter({ hasText: promo.name })
      .first()
    await expect(card).toBeVisible()
    await expect(card).toContainText(/left at promo price|Promo sold out/)
    await expect(card).toContainText(/\d+%/)
    await expect(card.getByTestId('shop-promo-countdown')).toBeVisible()

    // Select the promo stackable shop item (defaults to the whole stack, then
    // reduce to one unit) and a tradable give inventory item.
    const cardButton = card.locator('button[aria-pressed]').first()
    await cardButton.click()
    await expect(cardButton).toHaveAttribute('aria-pressed', 'true')
    await expect(card.getByTestId('shop-selected-qty')).toContainText('Selected ')
    const receiveQty = card.getByRole('textbox', { name: /quantity$/i })
    await receiveQty.fill('1')
    await receiveQty.blur()
    await expect(receiveQty).toHaveValue('1')
    await expect(card.getByTestId('shop-selected-qty')).toContainText('Selected 1 of ')
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .filter({ hasText: 'Sticker | Banana' })
      .first()
    await inventoryCard.locator('button[aria-pressed]').first().click()

    const offerBar = page.getByTestId('shop-offer-bar')
    const tradeButton = offerBar.getByRole('button', { name: 'Trade with Shop' })
    await expect(tradeButton).toBeEnabled({ timeout: 20_000 })
    await expect(page.getByTestId('shop-required-topup')).toBeVisible()
    await expect(page.getByTestId('shop-balance-after')).not.toHaveText('…')
    await expect(page.getByTestId('shop-offer-status')).toContainText('Ready to trade')

    await tradeButton.click()
    const dialog = page.getByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    await expect(dialog).toBeVisible()
    await expect(dialog).toContainText('Give items')
    await expect(dialog).toContainText('Receive shop items')
    await expect(dialog).toContainText('Promo savings')
    await expect(dialog).toContainText('Required Vault top-up')
    await expect(dialog).toContainText('Vault Balance after')
    await expect(dialog).toContainText('Market Balance is never used')

    const [executeResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/shop/execute') && res.request().method() === 'POST',
      ),
      dialog.getByRole('button', { name: 'Confirm shop trade' }).click(),
    ])
    expect(executeResponse.status()).toBe(200)
    const executeRequest = executeResponse.request()
    expect(executeRequest.headers()['x-idempotency-key']).toMatch(/^shop-/)
    const executeBody = executeRequest.postDataJSON() as {
      receive_items: Array<{ expected_unit_price_cents?: number }>
      expected_give_value_cents?: number
      expected_receive_value_cents?: number
      expected_topup_cents?: number
    }
    expect(executeBody.expected_give_value_cents).toBeGreaterThan(0)
    expect(executeBody.expected_receive_value_cents).toBeGreaterThan(0)
    expect(executeBody.expected_topup_cents).toBeGreaterThanOrEqual(0)
    expect(executeBody.receive_items[0]?.expected_unit_price_cents).toBeGreaterThan(0)

    await waitForToast(page, /Shop trade complete/i)
    const resultBanner = page.getByTestId('shop-trade-result')
    await expect(resultBanner).toContainText('Shop trade complete')
    await expect(resultBanner).toContainText(promo.name)

    const result = (await executeResponse.json()) as {
      balance_after_cents: number
      required_topup_cents: number
    }
    const me = await ctx.get<{ balances: { vault_cents: number } }>('/api/me')
    expect(me.balances.vault_cents).toBe(result.balance_after_cents)
    const inventory = await ctx.get<{ items: Array<{ sku: string }> }>(
      '/api/inventory?group_by=none',
    )
    expect(inventory.items.some((item) => item.sku === promo.sku)).toBeTruthy()
    const afterPage = await ctx.get<ShopPage>(
      `/api/exchange/shop/items?search=${encodeURIComponent(promo.sku)}&per_page=10`,
    )
    const afterItem = afterPage.items.find((item) => item.sku === promo.sku)
    expect(afterItem?.stock_units).toBe(promo.stock_units - 1)

    // Selection resets after success.
    await expect(page.getByTestId('shop-offer-status')).toContainText(
      'Add VAULT730 Shop items and tradable inventory items to start a trade.',
    )
    await expect(tradeButton).toBeDisabled()

    // Mobile drawers and narrow-width overflow stay clean.
    await page.setViewportSize({ width: 360, height: 780 })
    await expectNoHorizontalOverflow(page, 'Shop @ 360px')
    await page.setViewportSize({ width: 390, height: 844 })
    await expectNoHorizontalOverflow(page, 'Shop @ 390px')
    await page.getByRole('button', { name: /Your inventory/ }).click()
    await expect(page.getByRole('dialog', { name: 'Your inventory' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Your inventory' })).toBeHidden()
    await page.getByRole('button', { name: /^Filters/ }).click()
    await expect(page.getByRole('dialog', { name: 'Shop filters' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Shop filters' })).toBeHidden()
  })

  test('deep-links shop from /exchange?tab=trade and disables execute when give exceeds receive', async ({
    ctx,
  }) => {
    const expensivePage = await ctx.get<ShopPage>(
      '/api/exchange/shop/items?in_stock=true&sort=price_desc&per_page=60',
    )
    const expensive = expensivePage.items.find((item) => item.stackable && item.in_stock)
    const cheapPage = await ctx.get<ShopPage>(
      '/api/exchange/shop/items?in_stock=true&sort=price_asc&per_page=10',
    )
    const cheap = cheapPage.items.find((item) => item.stackable)
    expect(expensive, 'expected an expensive stackable shop item').toBeTruthy()
    expect(cheap, 'expected a cheap stackable shop item').toBeTruthy()
    if (!expensive || !cheap) {
      return
    }
    await ctx.createTrader({
      vaultCents: 10_000_000,
      items: [{ sku: expensive.sku, quantity: 1 }],
      goto: '',
    })
    const { page } = ctx
    await page.goto('/exchange?tab=trade&partner=shop')
    await waitForRouteReady(page)
    await expect(page.getByLabel('Trade partner')).toHaveValue('shop')
    await expect(page).toHaveURL(/tab=trade/)
    await expect(page).toHaveURL(/partner=shop/)
    await page.getByRole('button', { name: /^Filters/ }).click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Shop filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('shop-filter-sidebar')).toBeVisible()

    const shopSearch = filtersDrawer.getByLabel('Search VAULT730 Shop')
    const [cheapResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().includes('/api/exchange/shop/items') &&
          res.url().includes(`search=${encodeURIComponent(cheap.sku)}`),
      ),
      shopSearch.fill(cheap.sku),
    ])
    expect(cheapResponse.ok()).toBeTruthy()
    await waitForRouteReady(page)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    const cheapCard = page
      .getByTestId('shop-grid')
      .getByTestId('shop-item-card')
      .filter({ hasText: cheap.name })
      .first()
    await expect(cheapCard).toBeVisible()
    await cheapCard.locator('button[aria-pressed]').first().click()

    const inventorySearch = page.getByLabel('Search your inventory')
    await inventorySearch.fill(expensive.sku)
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .first()
    await expect(inventoryCard).toBeVisible()
    await inventoryCard.locator('button[aria-pressed]').first().click()

    await expect(page.getByTestId('shop-no-payout-warning')).toContainText('No payout', {
      timeout: 20_000,
    })
    await expect(page.getByTestId('shop-no-payout-warning')).toContainText(
      'never pays cash or Vault Balance',
    )
    await expect(page.getByTestId('shop-offer-bar').getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
    await expect(page.getByRole('dialog')).toHaveCount(0)
  })

  test('revalidates a 409 shop_trade_conflict after deterministic promo exhaustion and requires re-confirm', async ({
    ctx,
  }) => {
    test.setTimeout(180_000)
    const promoPage = await ctx.get<ShopPage>(
      '/api/exchange/shop/items?only_promo=true&in_stock=true&per_page=60',
    )
    const promo = promoPage.items.find(
      (item) =>
        item.stackable &&
        item.effective_available_units > 0 &&
        item.promo_remaining_qty != null &&
        item.promo_remaining_qty > 0 &&
        item.promo_remaining_qty < item.stock_units,
    )
    expect(
      promo,
      'expected a stackable promo item with remaining promo units below tracked stock',
    ).toBeTruthy()
    if (!promo || promo.promo_remaining_qty == null) {
      return
    }
    const cheapPage = await ctx.get<ShopPage>(
      '/api/exchange/shop/items?in_stock=true&sort=price_asc&per_page=10',
    )
    const cheapGive = cheapPage.items.find((item) => item.stackable)
    expect(cheapGive, 'expected a cheap stackable give item').toBeTruthy()
    if (!cheapGive) {
      return
    }
    await ctx.createTrader({
      vaultCents: 10_000_000,
      items: [{ sku: cheapGive.sku, quantity: 1 }],
      goto: '',
    })
    const { page } = ctx
    await page.goto('/exchange?tab=trade&partner=shop')
    await waitForRouteReady(page)
    await page.getByRole('button', { name: /^Filters/ }).click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Shop filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('shop-filter-sidebar')).toBeVisible()
    const search = filtersDrawer.getByLabel('Search VAULT730 Shop')
    const [searchResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().includes('/api/exchange/shop/items') &&
          res.url().includes(`search=${encodeURIComponent(promo.sku)}`),
      ),
      search.fill(promo.sku),
    ])
    expect(searchResponse.ok()).toBeTruthy()
    await waitForRouteReady(page)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    const card = page
      .getByTestId('shop-grid')
      .getByTestId('shop-item-card')
      .filter({ hasText: promo.name })
      .first()
    await expect(card).toBeVisible()
    await card.locator('button[aria-pressed]').first().click()
    const inventorySearch = page.getByLabel('Search your inventory')
    await inventorySearch.fill(cheapGive.sku)
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .filter({ hasText: cheapGive.name })
      .first()
    await expect(inventoryCard).toBeVisible()
    await inventoryCard.locator('button[aria-pressed]').first().click()
    const tradeButton = page
      .getByTestId('shop-offer-bar')
      .getByRole('button', { name: 'Trade with Shop' })
    await expect(tradeButton).toBeEnabled({ timeout: 20_000 })

    // Deterministically exhaust the promo allocation through normal Vault
    // checkout (leaving tracked stock above zero) so the shop price changes
    // from promo to normal and the next execute returns 409 shop_trade_conflict.
    const checkout = await ctx.post<{ total_cents: number }>('/api/vault/checkout', {
      items: [{ sku: promo.sku, qty: promo.promo_remaining_qty }],
    })
    expect(checkout.total_cents).toBeGreaterThan(0)

    await tradeButton.click()
    const dialog = page.getByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    await expect(dialog).toBeVisible()
    const [conflictResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/shop/execute') && res.request().method() === 'POST',
      ),
      dialog.getByRole('button', { name: 'Confirm shop trade' }).click(),
    ])
    expect(conflictResponse.status()).toBe(409)
    const conflictBody = (await conflictResponse.json()) as { error?: { code?: string } }
    expect(conflictBody.error?.code).toBe('shop_trade_conflict')
    await expect(dialog.getByTestId('shop-submit-error')).toContainText('Shop trade conflict')
    const revalidate = dialog.getByRole('button', { name: 'Accept updated prices' })
    await expect(revalidate).toBeVisible({ timeout: 20_000 })
    await expect(dialog.getByRole('button', { name: 'Confirm shop trade' })).toBeDisabled()

    const [revalidatePreview] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/shop/preview') && res.request().method() === 'POST',
      ),
      revalidate.click(),
    ])
    expect(revalidatePreview.ok()).toBeTruthy()
    const confirmButton = dialog.getByRole('button', { name: 'Confirm shop trade' })
    await expect(confirmButton).toBeEnabled({ timeout: 20_000 })
    const [successResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith('/api/exchange/shop/execute') && res.request().method() === 'POST',
      ),
      confirmButton.click(),
    ])
    expect(successResponse.status()).toBe(200)
    expect(successResponse.request().headers()['x-idempotency-key']).not.toBe(
      conflictResponse.request().headers()['x-idempotency-key'],
    )
    await waitForToast(page, /Shop trade complete/i)
    await expect(page.getByTestId('shop-trade-result')).toContainText('Shop trade complete')
  })
})
