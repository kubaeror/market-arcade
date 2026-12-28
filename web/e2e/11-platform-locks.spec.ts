import { expect, test, waitForRouteReady, type TestCtx } from './helpers'

const BANANA_SKU = 'sticker-34_stack'
const HIGH_STICKER_SKU = 'sticker-103_stack'

interface InventoryRow {
  kind: string
  id: string
  sku: string
  qty: number
  locked: boolean
  lock_scope: string
  locked_market: boolean
  locked_non_market: boolean
  lock_kind: string | null
  unlock_at_ms: number | null
  status: string
}

interface InventoryPage {
  items: InventoryRow[]
}

async function inventoryFor(ctx: TestCtx, sku: string): Promise<InventoryRow> {
  const page = await ctx.get<InventoryPage>('/api/inventory?group_by=none')
  const row = page.items.find((item) => item.sku === sku && item.kind === 'stack')
  expect(row, `expected owned stack for ${sku}`).toBeTruthy()
  return row as InventoryRow
}

/** Seller lists 1 unit at 1¢; buyer buys it through the real Market order API. */
async function restingAskPrice(ctx: TestCtx, sku: string): Promise<number> {
  const book = await ctx.get<{ best_bid_cents: number | null }>(
    `/api/market/items/${encodeURIComponent(sku)}/book`,
  )
  return Math.max(1, (book.best_bid_cents ?? 0) + 1_000)
}

async function acquireOnMarket(
  ctx: TestCtx,
  sku: string,
  buyerOptions: { marketCents?: number; vaultCents?: number } = {},
): Promise<{ buyerId: string }> {
  await ctx.createTrader({ items: [{ sku, quantity: 1 }], goto: '' })
  const askPrice = await restingAskPrice(ctx, sku)
  const ask = await ctx.post<{ order: { id: string; status: string } }>('/api/market/orders', {
    kind: 'limit',
    side: 'sell',
    sku,
    price_cents: askPrice,
    qty: 1,
  })
  expect(ask.order.status).toBe('open')
  const buyer = await ctx.createTrader({
    marketCents: buyerOptions.marketCents ?? 100_000,
    vaultCents: buyerOptions.vaultCents ?? 0,
    goto: '',
  })
  const fill = await ctx.post<{ order: { filled_qty: number; status: string }; trades: unknown[] }>(
    '/api/market/orders',
    {
      kind: 'limit',
      side: 'buy',
      sku,
      price_cents: askPrice,
      qty: 1,
    },
  )
  expect(fill.trades.length).toBeGreaterThan(0)
  expect(fill.order.filled_qty).toBe(1)
  return { buyerId: buyer.id }
}

async function acquireOnVault(
  ctx: TestCtx,
  sku: string,
): Promise<{ lockUntilMs: number; worldTimeMs: number }> {
  const result = await ctx.post<{
    lock_until_ms: number
    world_time_ms: number
    total_cents: number
  }>('/api/vault/checkout', {
    items: [{ sku, qty: 1 }],
  })
  expect(result.total_cents).toBeGreaterThan(0)
  expect(result.lock_until_ms).toBeGreaterThan(result.world_time_ms)
  return { lockUntilMs: result.lock_until_ms, worldTimeMs: result.world_time_ms }
}

async function advancePastLock(ctx: TestCtx, lockUntilMs: number, worldTimeMs: number) {
  const ticks = Math.ceil((lockUntilMs - worldTimeMs) / 300_000)
  expect(ticks).toBeGreaterThan(0)
  await ctx.testHelper('/ticks', { ticks: ticks + 1 })
}

test.describe('Platform-scoped trade locks (Market vs Vault/Trade)', () => {
  test.setTimeout(180_000)

  test('Market-acquired item relists on Market immediately while Vault/Trade venues stay disabled until expiry', async ({
    ctx,
  }) => {
    const { buyerId } = await acquireOnMarket(ctx, BANANA_SKU, { vaultCents: 10_000_000 })
    const { page } = ctx

    const acquired = await inventoryFor(ctx, BANANA_SKU)
    expect(acquired.locked_market).toBe(false)
    expect(acquired.locked_non_market).toBe(true)
    expect(acquired.lock_scope).toBe('non_market')
    expect(acquired.lock_kind).toBe('purchase')

    // Inventory tile + drawer show the Vault/Trade lock and disable only
    // Vault/Trade actions; Market listing stays available.
    await page.goto('/inventory')
    await waitForRouteReady(page)
    const tile = page
      .locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`)
      .first()
    await expect(tile).toBeVisible()
    await expect(tile.getByText(/Locked on Vault\/Trade/).first()).toBeVisible()
    await tile.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()
    const drawer = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await expect(drawer).toBeVisible()
    await drawer.getByRole('tab', { name: 'Actions' }).click()
    await expect(drawer.getByRole('button', { name: 'Sell to VAULT730' })).toBeDisabled()
    await expect(drawer.getByRole('button', { name: 'Exchange' })).toBeDisabled()
    await expect(drawer.getByRole('link', { name: /List on Market/ })).toBeVisible()
    await expect(drawer.getByText(/Vault\/Trade actions unlock/i).first()).toBeVisible()
    await page.keyboard.press('Escape')

    // Vault detail page rejects Vault sell while locked on Vault/Trade.
    await page.goto(`/vault/${encodeURIComponent(BANANA_SKU)}`)
    await waitForRouteReady(page)
    await expect(page.getByRole('button', { name: 'Sell yours' })).toBeDisabled()
    await expect(page.getByText(/Locked on Vault\/Trade/i).first()).toBeVisible()

    // Trade workspace (Platform 2) card is disabled with platform copy.
    await page.goto('/trade')
    await waitForRouteReady(page)
    const tradeCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .filter({ hasText: 'Sticker | Banana' })
      .first()
    await expect(tradeCard).toContainText(/Locked on Vault\/Trade/)
    await expect(tradeCard.locator('button[aria-pressed]').first()).toBeDisabled()

    // Market ticket still sees the unit as available to sell on Market and
    // can place an ask immediately (same-platform relist allowed).
    await page.goto(`/market/${encodeURIComponent(BANANA_SKU)}?side=sell`)
    await waitForRouteReady(page)
    const ticket = page.getByTestId('order-ticket')
    await expect(ticket.getByRole('button', { name: 'Sell', exact: true })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    const askPriceCents = await restingAskPrice(ctx, BANANA_SKU)
    await ticket.getByLabel('Limit price').fill((askPriceCents / 100).toFixed(2))
    await ticket.getByRole('button', { name: 'Preview' }).click()
    const placeAsk = ticket.getByRole('button', { name: 'Place ask' })
    await expect(placeAsk).toBeEnabled()
    const [orderResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/market/orders') && res.request().method() === 'POST',
      ),
      placeAsk.click(),
    ])
    expect(orderResponse.ok()).toBeTruthy()
    const order = (await orderResponse.json()) as { order: { id: string; status: string } }
    expect(order.order.status).toBe('open')
    const cancel = await page.request.delete(`/api/market/orders/${order.order.id}`)
    expect(cancel.ok()).toBeTruthy()

    // Expiry unlocks Platform 2 immediately (advance one purchase lock = 6 ticks).
    const current = await inventoryFor(ctx, BANANA_SKU)
    expect(current.unlock_at_ms).not.toBeNull()
    const status = await ctx.get<{ world_time_ms: number }>('/api/world/status')
    await advancePastLock(ctx, current.unlock_at_ms as number, status.world_time_ms)
    const unlocked = await inventoryFor(ctx, BANANA_SKU)
    expect(unlocked.locked_market).toBe(false)
    expect(unlocked.locked_non_market).toBe(false)
    await page.goto('/inventory')
    await waitForRouteReady(page)
    const unlockedTile = page
      .locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`)
      .first()
    await expect(unlockedTile).toBeVisible()
    await expect(unlockedTile.getByText(/Locked on Vault\/Trade/)).toHaveCount(0)
    await unlockedTile.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()
    const unlockedDrawer = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await unlockedDrawer.getByRole('tab', { name: 'Actions' }).click()
    await expect(unlockedDrawer.getByRole('button', { name: 'Sell to VAULT730' })).toBeEnabled()
    await expect(unlockedDrawer.getByRole('link', { name: /List on Market/ })).toBeVisible()
    expect(buyerId).toBeTruthy()
  })

  test('Vault-acquired item sells on Vault/Trade immediately while Market listing stays blocked until expiry', async ({
    ctx,
  }) => {
    await ctx.createTrader({ vaultCents: 10_000_000, goto: '' })
    const { lockUntilMs, worldTimeMs } = await acquireOnVault(ctx, BANANA_SKU)
    const { page } = ctx

    const acquired = await inventoryFor(ctx, BANANA_SKU)
    expect(acquired.locked_market).toBe(true)
    expect(acquired.locked_non_market).toBe(false)
    expect(acquired.lock_scope).toBe('market')
    expect(acquired.unlock_at_ms).toBe(lockUntilMs)

    await page.goto('/inventory')
    await waitForRouteReady(page)
    const tile = page
      .locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`)
      .first()
    await expect(tile).toBeVisible()
    await expect(tile.getByText(/Locked on Market/).first()).toBeVisible()
    await tile.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()
    const drawer = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await drawer.getByRole('tab', { name: 'Actions' }).click()
    await expect(drawer.getByRole('button', { name: 'Sell to VAULT730' })).toBeEnabled()
    await expect(drawer.getByRole('link', { name: 'Exchange' })).toBeVisible()
    await expect(drawer.getByRole('button', { name: 'List on Market' })).toBeDisabled()
    await expect(drawer.getByText(/Market actions unlock/i).first()).toBeVisible()
    await page.keyboard.press('Escape')

    // Vault detail allows same-platform sell; trade workspace allows giving.
    await page.goto(`/vault/${encodeURIComponent(BANANA_SKU)}`)
    await waitForRouteReady(page)
    await expect(page.getByRole('button', { name: 'Sell yours' })).toBeEnabled()
    const buybackPreview = await page.request.post('/api/vault/buyback/preview', {
      data: { items: [{ sku: BANANA_SKU, qty: 1 }] },
    })
    expect(buybackPreview.status()).toBe(200)

    await page.goto('/trade')
    await waitForRouteReady(page)
    const tradeCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .filter({ hasText: 'Sticker | Banana' })
      .first()
    await expect(tradeCard).toContainText(/Locked on Market/)
    const giveButton = tradeCard.locator('button[aria-pressed]').first()
    await expect(giveButton).toBeEnabled()
    await giveButton.click()
    await expect(giveButton).toHaveAttribute('aria-pressed', 'true')

    // Market ticket blocks the Market-locked stack with explicit lock copy/countdown.
    await page.goto(`/market/${encodeURIComponent(BANANA_SKU)}?side=sell`)
    await waitForRouteReady(page)
    const ticket = page.getByTestId('order-ticket')
    await expect(
      ticket.getByText(/You only have 0 available to sell — Locked on Market until/),
    ).toBeVisible()
    await expect(ticket.getByText(/Locked on Market until .* \(\d+ min\)/).first()).toBeVisible()
    await expect(ticket.getByRole('button', { name: 'Preview' })).toBeDisabled()

    // Expiry unlocks Market listing.
    await advancePastLock(ctx, lockUntilMs, worldTimeMs)
    const unlocked = await inventoryFor(ctx, BANANA_SKU)
    expect(unlocked.locked_market).toBe(false)
    await page.goto('/inventory')
    await waitForRouteReady(page)
    const unlockedTile = page
      .locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`)
      .first()
    await expect(unlockedTile.getByText(/Locked on Market/)).toHaveCount(0)
    await unlockedTile.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()
    const unlockedDrawer = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await unlockedDrawer.getByRole('tab', { name: 'Actions' }).click()
    await expect(unlockedDrawer.getByRole('link', { name: /List on Market/ })).toBeVisible()
  })

  test('Shop give blocks Vault/Trade-locked items and upgrader keeps Market-only locks stakeable', async ({
    ctx,
  }) => {
    // Buyer acquires HIGH_STICKER_SKU on Market (blocks Vault/Trade) and
    // BANANA_SKU on Vault (blocks Market only).
    await ctx.createTrader({ items: [{ sku: HIGH_STICKER_SKU, quantity: 1 }], goto: '' })
    const askPrice = await restingAskPrice(ctx, HIGH_STICKER_SKU)
    const ask = await ctx.post<{ order: { id: string } }>('/api/market/orders', {
      kind: 'limit',
      side: 'sell',
      sku: HIGH_STICKER_SKU,
      price_cents: askPrice,
      qty: 1,
    })
    expect(ask.order.id).toBeTruthy()
    await ctx.createTrader({ marketCents: 100_000, vaultCents: 10_000_000, goto: '' })
    const fill = await ctx.post<{ trades: unknown[] }>('/api/market/orders', {
      kind: 'limit',
      side: 'buy',
      sku: HIGH_STICKER_SKU,
      price_cents: askPrice,
      qty: 1,
    })
    expect(fill.trades.length).toBeGreaterThan(0)
    const vaultPage = await ctx.get<{
      items: Array<{
        sku: string
        stackable: boolean
        in_stock: boolean
        stock_units: number
        promo_purchase: boolean
      }>
    }>('/api/vault/items?in_stock=true&sort=price_asc&per_page=50')
    const vaultLockSku = vaultPage.items.find(
      (item) =>
        item.stackable && item.stock_units > 0 && !item.promo_purchase,
    )?.sku
    expect(vaultLockSku, 'expected a non-promo Vault stack').toBeTruthy()
    if (!vaultLockSku) {
      return
    }
    await acquireOnVault(ctx, vaultLockSku)

    const { page } = ctx
    const shopPage = await ctx.get<{
      items: Array<{ sku: string; stackable: boolean; in_stock: boolean; effective_available_units: number }>
    }>('/api/exchange/shop/items?in_stock=true&sort=price_asc&per_page=10')
    const cheapReceive = shopPage.items.find(
      (item) => item.stackable && item.in_stock && item.effective_available_units > 0,
    )
    expect(cheapReceive).toBeTruthy()

    // Shop workspace shows the NonMarket-locked give card disabled.
    await page.goto('/exchange?tab=trade&partner=shop')
    await waitForRouteReady(page)
    const shopGiveCard = page
      .getByTestId('trade-inventory-panel')
      .locator(`[data-testid="trade-item-card"][data-sku="${HIGH_STICKER_SKU}"]`)
      .first()
    await expect(shopGiveCard).toContainText(/Locked on Vault\/Trade/)
    await expect(shopGiveCard.locator('button[aria-pressed]').first()).toBeDisabled()

    // Server preview rejects the Vault/Trade-locked give with structured extras.
    const preview = await page.request.post('/api/exchange/shop/preview', {
      data: {
        give_instances: [],
        give_stacks: [{ sku: HIGH_STICKER_SKU, qty: 1 }],
        receive_items: [{ sku: cheapReceive!.sku, qty: 1 }],
      },
    })
    expect(preview.status()).toBe(400)
    const previewBody = (await preview.json()) as {
      error: { code: string; lock_scope?: string }
    }
    expect(previewBody.error.code).toBe('item_locked')
    expect(previewBody.error.lock_scope).toBe('non_market')

    // Games upgrader (Platform 2): Market-locked Banana is stakeable, while
    // the Market-acquired Vault/Trade lock disables the other stack.
    await page.goto('/games/upgrader')
    await waitForRouteReady(page)
    const bananaRow = page
      .locator(`[data-testid="upgrader-inventory-item"][data-sku="${vaultLockSku}"]`)
      .first()
    const highStickerRow = page
      .locator(`[data-testid="upgrader-inventory-item"][data-sku="${HIGH_STICKER_SKU}"]`)
      .first()
    await expect(bananaRow).toBeVisible()
    await expect(highStickerRow).toBeVisible()
    await expect(bananaRow).toContainText(/Locked on Market/)
    await expect(bananaRow.locator('input[type="number"]')).toBeEnabled()
    await expect(highStickerRow).toContainText(/Locked on Vault\/Trade/)
    await expect(highStickerRow.locator('input[type="number"]')).toBeDisabled()

  })
})
