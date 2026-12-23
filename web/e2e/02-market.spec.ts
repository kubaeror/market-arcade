import { expect, test, waitForToast } from './helpers'

const BANANA_SKU = 'sticker-34_stack'
const FAST_BANANA_SKU = 'sticker-4885_stack'

test.describe('Market', () => {
  test('filters/searches the catalog and previews/executes a basket leg', async ({ ctx }) => {
    await ctx.createTrader({ marketCents: 50_000 })
    const { page } = ctx

    // Search from the desktop filter panel (URL state is synced). Use a title
    // unique under substring search ("Banana" also matches "Bananart (Foil)").
    const search = page.getByPlaceholder('Search skins, cases, collections…').first()
    await search.fill('Sticker | Fast Banana')
    await expect(page).toHaveURL(/search=Sticker/)
    const searchCard = page.locator(`[data-testid="market-card"][data-sku="${FAST_BANANA_SKU}"]`)
    const card = page.locator(`[data-testid="market-card"][data-sku="${BANANA_SKU}"]`)
    await expect(searchCard).toBeVisible()
    await expect(page.getByTestId('market-card')).toHaveCount(1)

    // Category filter combines with the search.
    await page.getByLabel('Category', { exact: true }).selectOption('stickers')
    await expect(page).toHaveURL(/category=stickers/)
    await expect(searchCard).toBeVisible()

    // Reset restores the full catalog.
    await page.locator('aside').getByRole('button', { name: /Reset/ }).first().click()
    await expect(page).not.toHaveURL(/category=stickers/)
    await expect(page.getByTestId('market-card').first()).toBeVisible()

    // Add the Banana sticker as a limit-buy basket leg from the card.
    await search.fill('Sticker | Banana')
    await expect(card).toBeVisible()
    await card.getByRole('button', { name: /Add Sticker \| Banana to basket/i }).click()
    const basketButton = page.getByRole('button', { name: /Open basket/ })
    await expect(basketButton).toBeVisible()
    await basketButton.click()

    const drawer = page.getByRole('dialog', { name: /Basket/ })
    await expect(drawer).toBeVisible()
    await drawer.getByRole('button', { name: 'Preview' }).click()
    await expect(drawer.getByText('Sequential preview')).toBeVisible()
    await drawer.getByRole('button', { name: 'Execute basket' }).click()
    const confirm = page.getByRole('dialog', { name: 'Execute basket?' })
    await expect(confirm).toBeVisible()
    const [response] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().includes('/api/market/baskets/execute') && res.request().method() === 'POST',
      ),
      confirm.getByRole('button', { name: /Execute 1 leg/ }).click(),
    ])
    expect(response.ok()).toBeTruthy()
    await expect(drawer.getByText('Execution result')).toBeVisible()
    await expect(drawer.getByText(/1 executed/)).toBeVisible()
  })

  test('places limit buy/sell orders, cancels them, and creates a ladder and an iceberg', async ({ ctx }) => {
    await ctx.createTrader({
      marketCents: 100_000,
      items: [{ sku: BANANA_SKU, quantity: 10 }],
    })
    const { page } = ctx
    await page.goto(`/market/${BANANA_SKU}`)
    await expect(page.getByRole('heading', { name: /Sticker \| Banana/ }).first()).toBeVisible()

    const ticket = page.getByTestId('order-ticket')
    await expect(ticket).toBeVisible()

    const placeOrder = async (buttonName: string) => {
      const [response] = await Promise.all([
        page.waitForResponse(
          (res) =>
            res.url().endsWith('/api/market/orders') && res.request().method() === 'POST',
        ),
        ticket.getByRole('button', { name: buttonName }).click(),
      ])
      expect(response.ok(), `place order ${buttonName}`).toBeTruthy()
    }

    // Limit buy resting below the reference price (book has no asks on a fresh world).
    await ticket.getByLabel('Limit price').fill('0.25')
    await ticket.getByRole('button', { name: 'Preview' }).click()
    await expect(ticket.getByText('Limit preview')).toBeVisible()
    await placeOrder('Place bid')
    await waitForToast(page, /BUY limit/i)

    // Limit sell the seeded stack (rests as an ask).
    await ticket.getByRole('button', { name: 'Sell', exact: true }).click()
    await ticket.getByLabel('Limit price').fill('0.95')
    await ticket.getByLabel('Quantity (exact)').fill('2')
    await ticket.getByRole('button', { name: 'Preview' }).click()
    await expect(ticket.getByRole('button', { name: 'Place ask' })).toBeEnabled()
    await placeOrder('Place ask')
    await waitForToast(page, /SELL limit/i)

    // Cancel both resting limit orders from My orders.
    await page.getByRole('button', { name: 'My orders' }).click()
    const ordersDrawer = page.getByRole('dialog', { name: 'My orders' })
    await expect(ordersDrawer).toBeVisible()
    for (let index = 0; index < 2; index += 1) {
      const cancelButton = ordersDrawer.getByRole('button', { name: 'Cancel', exact: true }).first()
      await expect(cancelButton).toBeVisible()
      await cancelButton.click()
      const cancelDialog = page.getByRole('dialog', { name: 'Cancel order?' })
      await expect(cancelDialog).toBeVisible()
      const [response] = await Promise.all([
        page.waitForResponse(
          (res) => res.url().includes('/api/market/orders/') && res.request().method() === 'DELETE',
        ),
        cancelDialog.getByRole('button', { name: 'Cancel order' }).click(),
      ])
      expect(response.ok()).toBeTruthy()
      await expect(cancelDialog).toBeHidden()
      await expect(
        ordersDrawer.getByRole('button', { name: 'Cancel', exact: true }),
      ).toHaveCount(1 - index)
    }
    await ordersDrawer.getByRole('button', { name: 'Close', exact: true }).click()
    await expect(ordersDrawer).toBeHidden()

    // Ladder: 3 steps between 0.20 and 0.30.
    await ticket.getByRole('tab', { name: /Ladder/ }).click()
    await ticket.getByLabel('Start price').fill('0.20')
    await ticket.getByLabel('End price').fill('0.30')
    await ticket.getByRole('button', { name: 'Preview ladder' }).click()
    await expect(ticket.getByRole('button', { name: 'Create ladder' })).toBeEnabled()
    const [ladderResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/market/ladders') && res.request().method() === 'POST',
      ),
      ticket.getByRole('button', { name: 'Create ladder' }).click(),
    ])
    expect(ladderResponse.ok()).toBeTruthy()
    await waitForToast(page, /Ladder placed/i)

    // Iceberg: 3 total, 1 visible tip.
    await ticket.getByRole('tab', { name: /Iceberg/ }).click()
    await ticket.getByLabel('Total quantity (exact)').fill('3')
    await ticket.getByLabel('Tip quantity (exact)').fill('1')
    await ticket.getByRole('button', { name: 'Preview' }).click()
    await expect(ticket.getByRole('button', { name: 'Place iceberg' })).toBeEnabled()
    await placeOrder('Place iceberg')
    await waitForToast(page, /Order accepted/i)

    // Ladder and iceberg are visible in My orders → Ladders & icebergs.
    await page.getByRole('button', { name: 'My orders' }).click()
    const drawer = page.getByRole('dialog', { name: 'My orders' })
    await drawer.getByRole('tab', { name: /Ladders & icebergs/ }).click()
    await expect(drawer.getByText('Iceberg groups').first()).toBeVisible()
    await expect(drawer.getByText(/Ladders/).first()).toBeVisible()
  })
})
