import {
  expect,
  expectNoHorizontalOverflow,
  test,
  waitForRouteReady,
  waitForToast,
} from './helpers'

test.describe('Exchange CS.MONEY trade workspace', () => {
  test('deep-links unlocked contact partner books, syncs filters/favorites/sort and opens inspect + mobile drawers', async ({
    ctx,
  }) => {
    const trader = await ctx.createTrader({
      vaultCents: 100_000,
      items: [{ sku: 'sticker-34_stack', quantity: 3 }],
    })
    await ctx.testHelper('/contacts', {
      profile_id: trader.id,
      contact: 'mara_voss',
      level: 1,
    })
    const { page } = ctx
    await page.goto('/exchange?tab=trade&partner=contact_mara_voss')
    await waitForRouteReady(page)

    await expect(page.getByRole('heading', { name: 'Exchange', level: 1 })).toBeVisible()
    await expect(page.getByTestId('trade-shell')).toBeVisible()
    await expect(page.getByTestId('trade-inventory-panel')).toBeVisible()
    await expect(page.getByLabel('Trade partner')).toHaveValue('contact_mara_voss')
    await expect(page).toHaveURL(/tab=trade/)
    await expect(page).toHaveURL(/partner=contact_mara_voss/)
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

    // Partner selector groups every partner kind from the CS.MONEY toolbar.
    await expect(page.getByLabel('Trade partner').locator('optgroup[label="House desk"]')).toBeAttached()
    await expect(page.getByLabel('Trade partner').locator('optgroup[label="Bot firms"]')).toBeAttached()
    await expect(page.getByLabel('Trade partner').locator('optgroup[label="Contacts"]')).toBeAttached()

    // Filters live in the accessible drawer opened from the header trigger.
    const filtersTrigger = page.getByRole('button', { name: /^Filters/ })
    await filtersTrigger.click()
    const filtersDrawer = page.getByRole('dialog', { name: 'Trade filters' })
    await expect(filtersDrawer).toBeVisible()
    await expect(filtersDrawer.getByTestId('trade-filter-sidebar')).toBeVisible()

    // Filters, price presets and saved-preset application sync the URL.
    await filtersDrawer.getByRole('checkbox', { name: /Only below Steam/ }).click()
    await expect(page).toHaveURL(/only_below_steam=1/)
    await filtersDrawer.getByRole('button', { name: 'Under $5' }).click()
    await expect(page).toHaveURL(/max_price_cents=500/)
    await expect(filtersDrawer.getByLabel('Saved filters')).toBeVisible()
    await filtersDrawer.getByLabel('Saved filters').selectOption('preset_knives')
    await filtersDrawer.getByRole('button', { name: 'Apply' }).click()
    await expect(page).toHaveURL(/category=knives/)
    await expect(page).toHaveURL(/partner=contact_mara_voss/)
    await expect(page).toHaveURL(/tab=trade/)
    await filtersDrawer.getByRole('button', { name: 'Reset', exact: true }).first().click()
    await expect(page).not.toHaveURL(/category=knives/)
    await expect(page).toHaveURL(/partner=contact_mara_voss/)
    const search = filtersDrawer.getByLabel('Search Trade inventory')
    await expect(search).toBeVisible()
    await search.fill('sticker')
    await expect(page).toHaveURL(/search=sticker/)
    await search.fill('')
    await expect(search).toHaveValue('')
    await expect(page).not.toHaveURL(/search=sticker/)
    await expect(page).not.toHaveURL(/(?:\?|&)search=/)
    await page.keyboard.press('Escape')
    await expect(filtersDrawer).toBeHidden()
    await page.getByLabel('Sort trade items').selectOption('below_steam')
    await expect(page).toHaveURL(/sort=below_steam/)

    // Favorites persist to the server and filter the partner book.
    const star = page
      .getByTestId('trade-grid')
      .getByRole('button', { name: /^Add .* to favorites$/ })
      .first()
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

    // Inspect modal from a partner card navigates with keyboard and Escape.
    await page
      .getByTestId('trade-grid')
      .getByRole('button', { name: /^Inspect / })
      .first()
      .click()
    const inspectModal = page.getByRole('dialog').filter({ has: page.getByTestId('trade-inspect-modal') })
    await expect(inspectModal).toBeVisible()
    await page.keyboard.press('ArrowRight')
    await expect(inspectModal).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(inspectModal).toBeHidden()

    // Switching partner preserves tab + synced filters in the URL.
    await page.getByLabel('Trade partner').selectOption('bot_collector')
    await expect(page).toHaveURL(/partner=bot_collector/)
    await expect(page).toHaveURL(/tab=trade/)
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

    // Trade Desk keeps the canonical default URL (no partner param) and paginates.
    await page.getByLabel('Trade partner').selectOption('trade_desk')
    await expect(page).not.toHaveURL(/partner=/)
    await expect(page).toHaveURL(/tab=trade/)
    await expect(page).not.toHaveURL(/search=|category=|favorites_only|page=/)
    await expect(
      page.getByTestId('trade-grid').getByTestId('trade-item-card').first(),
    ).toBeVisible()
    const nextPage = page.getByRole('button', { name: 'Next page' })
    await expect(nextPage).toBeVisible()
    await expect(nextPage).toBeEnabled()
    await nextPage.click()
    await expect(page).toHaveURL(/page=2/)
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()

    // Mobile drawers stay reachable and accessible.
    await page.setViewportSize({ width: 390, height: 844 })
    await expectNoHorizontalOverflow(page, 'Exchange trade @ 390px')
    await page.getByRole('button', { name: /Your inventory/ }).click()
    await expect(page.getByRole('dialog', { name: 'Your inventory' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Your inventory' })).toBeHidden()
    await page.getByRole('button', { name: /^Filters/ }).click()
    await expect(page.getByRole('dialog', { name: 'Trade filters' })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog', { name: 'Trade filters' })).toBeHidden()
  })

  test('counters an incoming local-profile offer from the prefilled CS.MONEY builder', async ({ ctx }) => {
    const target = await ctx.createTrader({
      vaultCents: 100_000,
      items: [{ sku: 'sticker-34_stack', quantity: 2 }],
    })
    const counterparty = await ctx.createTrader({
      vaultCents: 100_000,
      items: [{ sku: 'sticker-34_stack', quantity: 2 }],
      goto: '',
    })
    // The active API session is the counterparty: build an incoming pending offer to the target.
    const offer = await ctx.post<{ id: string }>('/api/exchange/offers', {
      partner_id: `profile_${target.id}`,
      give_instances: [],
      give_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      receive_instances: [],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 0,
      partner_topup_cents: 0,
      message: 'Counter me',
    })
    expect(offer.id).toBeTruthy()

    // Switch back to the target profile and open the incoming offer inbox.
    await ctx.post('/api/session/select', { profile_id: target.id, replace: true })
    const { page } = ctx
    await page.goto('/exchange?tab=offers')
    await waitForRouteReady(page)
    const incomingCard = page
      .getByTestId('offer-card')
      .filter({ hasText: 'Counter me' })
      .first()
    await expect(incomingCard).toBeVisible()
    await expect(incomingCard.getByTestId('offer-item-tile').first()).toBeVisible()
    await incomingCard.getByRole('button', { name: 'Counter' }).click()

    // Counter draft opens the Exchange trade builder with the partner and lines prefilled.
    await waitForRouteReady(page)
    await expect(page.getByTestId('trade-shell')).toBeVisible()
    await expect(page.getByLabel('Trade partner')).toHaveValue(`profile_${counterparty.id}`)
    await expect(page).toHaveURL(new RegExp(`partner=profile_${counterparty.id}`))
    await expect(page.getByLabel('Offer message')).toHaveValue('Counter me')
    await expect(
      page
        .getByTestId('trade-grid')
        .locator('button[aria-pressed="true"]')
        .first(),
    ).toBeVisible()

    await page.getByLabel('Partner top-up').fill('0.05')
    const counterButton = page
      .getByTestId('trade-offer-bar')
      .getByRole('button', { name: 'Send counter offer', exact: true })
    await expect(counterButton).toBeEnabled()
    await counterButton.click()
    const confirm = page.getByRole('dialog', { name: 'Send counter offer?' })
    await expect(confirm).toBeVisible()
    await expect(confirm).toContainText('Vault Balance after')
    const [counterResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().endsWith(`/api/exchange/offers/${offer.id}/counter`) &&
          res.request().method() === 'POST',
      ),
      confirm.getByRole('button', { name: 'Send counter offer' }).click(),
    ])
    expect(counterResponse.ok()).toBeTruthy()
    await expect(page).toHaveURL(/tab=offers/)
    await waitForToast(page, /Offer sent|Trade accepted|Partner countered|Offer declined/i)
  })
})
