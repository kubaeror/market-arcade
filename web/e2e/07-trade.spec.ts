import { expect, test, waitForRouteReady, waitForToast } from './helpers'

test.describe('Trade 1:1 CS.MONEY workspace', () => {
  test('filters, sorts, saves filters and settles a below-Steam trade', async ({ ctx }) => {
    await ctx.createTrader({
      vaultCents: 100_000,
      items: [{ sku: 'sticker-34_stack', quantity: 3 }],
      goto: '/trade',
    })
    const { page } = ctx
    await waitForRouteReady(page)
    await expect(page.getByRole('heading', { name: 'Trade', level: 1 })).toBeVisible()
    await expect(page.getByTestId('trade-filter-sidebar')).toBeVisible()
    await expect(page.getByLabel('Sort trade items')).toBeVisible()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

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
    await page.getByRole('button', { name: 'Only below Steam' }).click()
    await page.getByRole('button', { name: 'Under $5' }).click()
    const siteCard = page
      .getByTestId('trade-grid')
      .getByTestId('trade-item-card')
      .filter({ has: page.locator('button[aria-pressed]:not([disabled])') })
      .first()
    await siteCard.locator('button[aria-pressed]').first().click()
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .first()
    if (await inventoryCard.isVisible().catch(() => false)) {
      await inventoryCard.locator('button[aria-pressed]').first().click()
    }
    await page.getByLabel('Your Vault top-up').fill('10.00')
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
  })
})
