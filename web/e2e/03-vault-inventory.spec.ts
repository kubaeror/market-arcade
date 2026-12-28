import { expect, test, waitForToast } from './helpers'

const BANANA_SKU = 'sticker-34_stack'
const CHEAP_SKIN_SKU = 'skin-02ab67711447_bs_normal'
const KEYLESS_CAPSULE_SKU = 'crate-4090_stack'

test.describe('VAULT730, inventory and item systems', () => {
  test('adds to the cart, revalidates a stale price conflict and checks out', async ({ ctx }) => {
    const trader = await ctx.createTrader({ vaultCents: 50_000 })
    const { page } = ctx

    await page.goto('/vault')
    await expect(page.getByRole('heading', { name: 'VAULT730' }).first()).toBeVisible()
    const search = page.getByPlaceholder('Search skins, cases, collections…').first()
    await search.fill('Sticker | Banana')
    await expect(page).toHaveURL(/search=Sticker/)
    const card = page.locator(`[data-testid="vault-card"][data-sku="${BANANA_SKU}"]`)
    await expect(card).toBeVisible()

    await card.getByRole('button', { name: /Add Sticker \| Banana ×1 to VAULT730 cart/i }).click()
    await waitForToast(page, /added to your VAULT730 cart/i)
    const cartButton = page.getByRole('button', { name: /Open VAULT730 cart/ })
    await expect(cartButton).toBeVisible()

    // Simulate a stale client-side snapshot: the stored unit price no longer
    // matches the live shelf, so checkout must force the conflict review.
    await page.evaluate(
      ({ profileId, sku }) => {
        const key = `vault730_cart_${profileId}`
        const raw = window.localStorage.getItem(key)
        const lines = raw ? JSON.parse(raw) : []
        const next = lines.map((line: { sku: string; unitPriceCents: number }) =>
          line.sku === sku ? { ...line, unitPriceCents: Math.max(1, line.unitPriceCents - 10) } : line,
        )
        window.localStorage.setItem(key, JSON.stringify(next))
      },
      { profileId: trader.id, sku: BANANA_SKU },
    )
    await page.reload()
    await page.getByRole('button', { name: /Open VAULT730 cart/ }).click()

    const drawer = page.getByRole('dialog', { name: /VAULT730 cart/ })
    await expect(drawer).toBeVisible()
    const reviewButton = drawer.getByRole('button', { name: 'Review changes' })
    await expect(reviewButton).toBeVisible()
    await reviewButton.click()

    const conflict = page.getByRole('dialog', { name: /Prices or stock changed/ })
    await expect(conflict).toBeVisible()
    await expect(conflict.getByTestId('conflict-lines')).toBeVisible()
    const [checkoutResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/vault/checkout') && res.request().method() === 'POST',
      ),
      conflict.getByRole('button', { name: /Confirm new total/ }).click(),
    ])
    expect(checkoutResponse.ok()).toBeTruthy()
    await expect(drawer.getByTestId('checkout-success')).toBeVisible()
    await expect(conflict).toBeHidden()

    // The purchased sticker now sits in the inventory.
    const inventory = await ctx.get<{ items: Array<{ sku: string; qty: number }> }>(
      '/api/inventory?group_by=none',
    )
    expect(inventory.items.some((item) => item.sku === BANANA_SKU && item.qty >= 1)).toBeTruthy()
  })

  test('sells part of a stack to VAULT730 and moves part of the remainder to a locker', async ({ ctx }) => {
    const trader = await ctx.createTrader({ items: [{ sku: BANANA_SKU, quantity: 10 }] })
    const { page } = ctx
    await page.goto('/inventory')
    await expect(page.getByRole('heading', { name: 'Inventory', exact: true })).toBeVisible()

    const tile = page.locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`).first()
    await expect(tile).toBeVisible()
    await expect(tile.getByText('×10')).toBeVisible()
    await tile.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()

    const drawer = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await expect(drawer).toBeVisible()
    await drawer.getByRole('tab', { name: 'Actions' }).click()
    await drawer.getByRole('button', { name: 'Sell to VAULT730' }).click()

    const sellModal = page.getByRole('dialog', { name: /Sell to VAULT730/ })
    await expect(sellModal).toBeVisible()
    // Opening the modal from the item drawer preselects the full unlocked stack;
    // reduce the quantity to a partial sale of 3.
    await expect(sellModal.getByRole('checkbox').first()).toBeChecked()
    const qtyInput = sellModal.getByRole('textbox', { name: 'Sell quantity for Sticker | Banana' })
    await qtyInput.fill('3')
    await qtyInput.blur()
    await expect(sellModal.getByText('3 of 10 selected')).toBeVisible()
    await expect(sellModal.getByText(/Owned items/)).toBeVisible()
    // Server buyback preview appears before confirming.
    await expect(sellModal.getByRole('button', { name: /Sell 3 items/ })).toBeEnabled()
    const [sellResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/vault/buyback') && res.request().method() === 'POST',
      ),
      sellModal.getByRole('button', { name: /Sell 3 items/ }).click(),
    ])
    expect(sellResponse.ok()).toBeTruthy()
    const saleComplete = page.getByRole('dialog', { name: 'Sale complete' })
    await expect(saleComplete).toBeVisible()
    await expect(page.getByTestId('sell-success')).toBeVisible()
    await saleComplete.getByRole('button', { name: 'Done' }).click()

    // Opening the sell modal from the drawer closed the drawer; reopen it to move.
    await expect(drawer).toBeHidden()
    const tileAfter = page
      .locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`)
      .first()
    // Wait for the post-buyback inventory refetch before reopening the drawer.
    await expect(tileAfter.getByText('×7')).toBeVisible()
    await tileAfter.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()
    const drawerAgain = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await expect(drawerAgain).toBeVisible()
    await expect(drawerAgain.getByText(/×7|7 in stack/).first()).toBeVisible()
    await drawerAgain.getByRole('tab', { name: 'Actions' }).click()

    // Move 2 of the remaining 7 to the Flipping Stock locker.
    await drawerAgain.getByRole('button', { name: 'Move to locker' }).click()
    const moveModal = page.getByRole('dialog', { name: /Move to locker/ })
    await expect(moveModal).toBeVisible()
    await moveModal.getByRole('button', { name: /Flipping Stock/ }).click()
    const moveQty = moveModal.getByRole('textbox', { name: 'Move quantity for Sticker | Banana' })
    await moveQty.fill('2')
    await moveQty.blur()
    await expect(moveModal.getByText(/Moving 2 units to Flipping Stock/)).toBeVisible()
    const [moveResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/inventory/move') && res.request().method() === 'POST',
      ),
      moveModal.getByRole('button', { name: 'Move 2 of 7' }).click(),
    ])
    expect(moveResponse.ok()).toBeTruthy()
    await expect(moveModal).toBeHidden()
    await expect(drawerAgain).toBeHidden()

    const inventory = await ctx.get<{
      items: Array<{ sku: string; qty: number; locker_id?: string | null; effective_locker_id?: string | null }>
      lockers: Array<{ id: string; name: string; total_units: number }>
    }>('/api/inventory?group_by=none')
    const flipping = inventory.lockers.find((locker) => locker.name === 'Flipping Stock')
    expect(flipping?.total_units).toBe(2)
    const totalLeft = inventory.items
      .filter((item) => item.sku === BANANA_SKU)
      .reduce((sum, item) => sum + item.qty, 0)
    expect(totalLeft).toBe(7)
    expect(trader.id).toBeTruthy()
  })

  test('opens a keyless container and executes a 10→1 trade-up contract', async ({ ctx }) => {
    await ctx.createTrader({
      items: [
        { sku: KEYLESS_CAPSULE_SKU, quantity: 1 },
        { sku: CHEAP_SKIN_SKU, quantity: 10 },
      ],
    })
    const { page } = ctx

    await page.goto('/inventory/containers')
    await expect(page.getByRole('heading', { name: /Container Bay/ })).toBeVisible()
    const tile = page.locator(
      `[data-testid="container-tile"][data-sku="${KEYLESS_CAPSULE_SKU}"]`,
    )
    await expect(tile).toBeVisible()
    await tile.getByRole('button', { name: 'Open 1', exact: true }).click()

    const preview = page.getByRole('dialog', { name: /Open Enfu Sticker Capsule/ })
    await expect(preview).toBeVisible()
    const [openResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/containers/open') && res.request().method() === 'POST',
      ),
      preview.getByRole('button', { name: /Open 1 container/ }).click(),
    ])
    expect(openResponse.ok()).toBeTruthy()
    const results = page.getByRole('dialog', { name: /Container opened/ })
    await expect(results).toBeVisible()
    await results.getByRole('button', { name: 'Keep & close' }).click()
    await expect(results).toBeHidden()

    // Trade-Up builder: fill 10 slots with the seeded Consumer Grade instances.
    await page.goto('/trade-up')
    await expect(page.getByRole('heading', { name: /Trade-Up Contract/ })).toBeVisible()
    await expect(page.getByTestId('tradeup-slots')).toHaveAttribute('data-slot-count', '10')
    const addButtons = page
      .locator('[data-testid="tradeup-candidate"]')
      .getByRole('button', { name: /to contract$/ })
    for (let index = 0; index < 10; index += 1) {
      await expect(addButtons.first()).toBeVisible()
      await addButtons.first().click()
    }
    await expect(page.getByTestId('tradeup-preview').last()).toBeVisible()
    const signButton = page.getByRole('button', { name: 'Sign contract' }).first()
    await expect(signButton).toBeEnabled()
    await signButton.click()

    const confirm = page.getByRole('dialog', { name: 'Sign Trade-Up contract?' })
    await expect(confirm).toBeVisible()
    const [tradeUpResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/tradeups/execute') && res.request().method() === 'POST',
      ),
      confirm.getByRole('button', { name: 'Sign contract' }).click(),
    ])
    expect(tradeUpResponse.ok()).toBeTruthy()
    await expect(page.getByTestId('tradeup-result')).toBeVisible()
    await expect(page.getByText('Trade-Up complete')).toBeVisible()
  })

  test('blocks selling locked inventory to VAULT730', async ({ ctx }) => {
    await ctx.createTrader({ items: [{ sku: BANANA_SKU, quantity: 2, locked: true }] })
    const { page } = ctx
    await page.goto('/inventory')
    const tile = page.locator(`[data-testid="inventory-tile"][data-sku="${BANANA_SKU}"]`).first()
    await expect(tile).toBeVisible()
    await expect(tile.getByText('Locked').first()).toBeVisible()
    await tile.getByRole('button', { name: /Open Sticker \| Banana details/ }).click()
    const drawer = page.getByRole('dialog', { name: /Sticker \| Banana/ })
    await drawer.getByRole('tab', { name: 'Actions' }).click()
    await expect(drawer.getByRole('button', { name: 'Sell to VAULT730' })).toBeDisabled()
    await expect(drawer.getByText(/unlock|locked/i).first()).toBeVisible()
  })

  test('applies a sticker to a unique skin instance', async ({ ctx }) => {
    await ctx.createTrader({
      items: [
        { sku: CHEAP_SKIN_SKU, quantity: 1 },
        { sku: BANANA_SKU, quantity: 2 },
      ],
    })
    const { page } = ctx
    await page.goto('/inventory')
    const tile = page.locator(`[data-testid="inventory-tile"][data-sku="${CHEAP_SKIN_SKU}"]`).first()
    await expect(tile).toBeVisible()
    await tile.getByRole('button', { name: /Open MAG-7 \| Sand Dune \(Battle-Scarred\) details/ }).click()

    const drawer = page.getByRole('dialog', { name: /MAG-7 \| Sand Dune/ })
    await expect(drawer).toBeVisible()
    await drawer.getByRole('tab', { name: 'Actions' }).click()
    await drawer.getByRole('button', { name: /Apply sticker \(5 free\)/ }).click()

    const craft = page.getByRole('dialog', { name: /Sticker craft/ })
    await expect(craft).toBeVisible()
    await craft.getByRole('button', { name: /Add Sticker \| Banana to next slot/ }).click()
    const apply = craft.getByRole('button', { name: 'Apply 1 sticker' })
    await expect(apply).toBeEnabled()
    const [applyResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().includes('/stickers/apply') && res.request().method() === 'POST',
      ),
      apply.click(),
    ])
    expect(applyResponse.ok()).toBeTruthy()
    const applied = page.getByRole('dialog', { name: 'Stickers applied' })
    await expect(applied).toBeVisible()
    await expect(applied.getByTestId('sticker-success')).toBeVisible()
    await applied.getByRole('button', { name: 'Done' }).click()
  })
})
