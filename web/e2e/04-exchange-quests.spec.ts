import { expect, test, waitForRouteReady, waitForToast } from './helpers'

const BANANA_SKU = 'sticker-34_stack'

test.describe('Exchange, Quiet Desk, Lot House and progression', () => {
  test('requests an Exchange trade with the Trade Desk and fulfills a wanted ad', async ({ ctx }) => {
    const suffix = Date.now().toString(36).slice(-4)
    const wantedTitle = `Wanted ${suffix}`
    // Poster profile posts an escrowed wanted ad via the public API.
    const poster = await ctx.createTrader({ vaultCents: 50_000, goto: '' })
    await ctx.post('/api/wanted', {
      criteria: { sku: BANANA_SKU },
      quantity: 1,
      price_per_unit_cents: 50,
      partial_fill: false,
      title: wantedTitle,
    })

    // Second profile has the matching inventory and fulfils from the UI.
    await ctx.createTrader({
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5 }],
      goto: '/exchange',
    })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: /Exchange/ }).first()).toBeVisible()

    // CS.MONEY trade builder: select the whole stack, reduce it to 1 sticker, ask $0.10 partner top-up.
    await waitForRouteReady(page)
    await expect(page.getByLabel('Trade partner')).toHaveValue('trade_desk')
    const inventoryCard = page
      .getByTestId('trade-inventory-panel')
      .getByTestId('trade-item-card')
      .filter({ hasText: 'Sticker | Banana' })
      .first()
    await inventoryCard.locator('button[aria-pressed]').first().click()
    await expect(inventoryCard.getByTestId('trade-selected-qty')).toHaveText('Selected 5 of 5')
    const qtyInput = inventoryCard.getByRole('textbox', { name: /Sticker \| Banana quantity/ })
    await qtyInput.fill('1')
    await qtyInput.blur()
    await expect(inventoryCard.getByTestId('trade-selected-qty')).toHaveText('Selected 1 of 5')
    await page.getByLabel('Partner top-up').fill('0.10')
    const offerBar = page.getByTestId('trade-offer-bar')
    const requestTrade = offerBar.getByRole('button', { name: 'Request trade', exact: true })
    await expect(requestTrade).toBeEnabled()
    await requestTrade.click()
    const tradeConfirm = page.getByRole('dialog', { name: /Request trade with VAULT730 Trade Desk/ })
    await expect(tradeConfirm).toBeVisible()
    const [offerResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/exchange/offers') && res.request().method() === 'POST',
      ),
      tradeConfirm.getByRole('button', { name: 'Request trade' }).click(),
    ])
    expect(offerResponse.ok()).toBeTruthy()
    await expect(page).toHaveURL(/tab=offers/)
    await expect(page.getByTestId('offer-card').first()).toBeVisible()

    // Wanted board: fulfil the poster's ad.
    await page.getByRole('tab', { name: 'Wanted board' }).click()
    const adCard = page.getByTestId('wanted-ad-card').filter({ hasText: wantedTitle })
    await expect(adCard).toBeVisible()
    await adCard.getByRole('button', { name: 'Fulfill' }).click()

    const fulfill = page.getByRole('dialog', { name: new RegExp(`Fulfill wanted ad · ${wantedTitle}`) })
    await expect(fulfill).toBeVisible()
    const matchQty = fulfill.getByRole('textbox', { name: 'Sticker | Banana quantity' })
    await matchQty.fill('1')
    await matchQty.blur()
    const fulfillAction = fulfill.getByRole('button', { name: 'Fulfill 1 unit' })
    await expect(fulfillAction).toBeEnabled()
    await fulfillAction.click()

    const deliver = page.getByRole('dialog', { name: 'Deliver 1 unit to fulfill this ad?' })
    await expect(deliver).toBeVisible()
    const [fulfillResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().includes('/api/wanted/') && res.url().endsWith('/fulfill'),
      ),
      deliver.getByRole('button', { name: /Fulfill for \$0\.50/ }).click(),
    ])
    expect(fulfillResponse.ok()).toBeTruthy()
    const done = page.getByRole('dialog', { name: 'Fulfillment complete' })
    await expect(done).toBeVisible()
    await done.getByRole('button', { name: 'Done' }).click()
    expect(poster.id).toBeTruthy()
  })

  test('Quiet Desk is locked until Cipher is met, then unlocks and settles a private indication', async ({ ctx }) => {
    // Hardcore starts well below Cipher's $2,000 net-worth auto-unlock threshold
    // so the locked-state assertion is independent of world tick timing.
    const trader = await ctx.createTrader({ difficulty: 'hardcore' })
    const { page } = ctx
    await page.goto('/exchange?tab=quiet')
    await expect(page.getByText('Invite-only desk')).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Private deals, off the public tape.' })).toBeVisible()
    await expect(page.getByRole('button', { name: /Accept ask|Fulfill bid/ })).toHaveCount(0)

    // Unlock Cipher at Trust L1 (Quiet Desk perk) via the test helper.
    await ctx.testHelper('/contacts', {
      profile_id: trader.id,
      contact: 'cipher_nowak',
      level: 1,
    })
    await page.reload()
    await expect(page.getByRole('heading', { name: /Tomasz “Cipher” Nowak/ })).toBeVisible()
    await expect(page.getByRole('tab', { name: /Quiet bids & asks/ })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Quiet bids' })).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Quiet asks' })).toBeVisible()

    // Prefer a counterparty ask (no inventory needed); fall back to seeding a bid SKU.
    const indications = await ctx.get<{
      items: Array<{ id: string; side: 'bid' | 'ask'; sku: string; stackable: boolean; qty_remaining: number }>
    }>('/api/quiet/indications')
    expect(indications.items.length).toBeGreaterThan(0)
    const ask = indications.items.find((item) => item.side === 'ask')
    let actionLabel = 'Accept ask'
    if (!ask) {
      const bid = indications.items.find((item) => item.side === 'bid')
      expect(bid).toBeTruthy()
      await ctx.testHelper('/items', {
        profile_id: trader.id,
        sku: bid!.sku,
        quantity: bid!.stackable ? 5 : 1,
      })
      actionLabel = 'Fulfill bid'
      await page.reload()
      await expect(page.getByRole('heading', { name: 'Quiet bids' })).toBeVisible()
    } else {
      // Ensure Vault Balance covers a high-FVM ask.
      await ctx.testHelper('/funds', {
        profile_id: trader.id,
        wallet: 'vault',
        amount_cents: 500_000,
      })
    }
    const actionButtons = page.getByRole('button', { name: actionLabel, exact: true })
    await expect(actionButtons.first()).toBeVisible()
    await actionButtons.first().click()

    // Indication builder opens with a server quote; if it is a bid, select inventory.
    if (!ask) {
      const pickButtons = page.locator('button[aria-pressed]').filter({ has: page.locator('img') })
      const instanceButton = page.getByRole('button', { name: /^Add / }).first()
      const qtyBox = page.getByRole('textbox', { name: /quantity$/ }).first()
      if (await qtyBox.isVisible().catch(() => false)) {
        await qtyBox.fill('1')
        await qtyBox.blur()
      } else if (await instanceButton.isVisible().catch(() => false)) {
        await instanceButton.click()
      } else {
        await pickButtons.first().click()
      }
    }
    const confirmDeal = page.getByRole('button', { name: 'Confirm Quiet deal' }).first()
    await expect(confirmDeal).toBeEnabled()
    await confirmDeal.click()
    const quietConfirm = page.getByRole('dialog', { name: 'Confirm Quiet deal?' })
    await expect(quietConfirm).toBeVisible()
    await expect(quietConfirm.getByText(/Explicit quiet-trade warning/)).toBeVisible()
    const [quietResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/quiet/execute') && res.request().method() === 'POST',
      ),
      quietConfirm.getByRole('button', { name: 'Confirm Quiet deal' }).click(),
    ])
    expect(quietResponse.ok()).toBeTruthy()
    await waitForToast(page, /Quiet deal|Quiet counteroffer|Quiet deal declined|Quiet offer updated/i)
  })

  test('creates a bundle lot, lists it, and buys it from another profile', async ({ ctx }) => {
    const suffix = Date.now().toString(36).slice(-4)
    const lotTitle = `Bundle ${suffix}`
    await ctx.createTrader({
      items: [{ sku: BANANA_SKU, quantity: 5 }],
      goto: '/exchange?tab=lots',
    })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: 'Lot House', exact: true })).toBeVisible()

    await page.getByRole('button', { name: 'New bundle lot' }).click()
    const wizard = page.getByRole('dialog', { name: 'New bundle lot' })
    await expect(wizard).toBeVisible()
    const qty = wizard.getByRole('textbox', { name: 'Sticker | Banana quantity' })
    await qty.fill('2')
    await qty.blur()
    await wizard.getByRole('button', { name: /Continue with 1 position/ }).click()
    await wizard.getByPlaceholder('0.00').fill('0.25')
    await wizard.getByPlaceholder('e.g. Sticker capsule bundle').fill(lotTitle)
    await expect(wizard.getByText('Server bundle preview')).toBeVisible()
    await wizard.getByRole('button', { name: 'Review bundle' }).click()
    await wizard.getByRole('button', { name: 'List bundle lot' }).click()

    const listConfirm = page.getByRole('dialog', { name: 'List this bundle lot?' })
    await expect(listConfirm).toBeVisible()
    const [createResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/lots/bundles') && res.request().method() === 'POST',
      ),
      listConfirm.getByRole('button', { name: /List for \$0\.25/ }).click(),
    ])
    expect(createResponse.ok()).toBeTruthy()
    const created = await createResponse.json()

    // A different profile buys the whole lot from the UI.
    await ctx.createTrader({ vaultCents: 50_000, goto: '/exchange?tab=lots' })
    const search = page.getByPlaceholder('Search bundles by title, description or SKU…')
    await search.fill(lotTitle)
    const card = page.getByTestId('bundle-lot-card').filter({ hasText: lotTitle })
    await expect(card).toBeVisible()
    await card.getByRole('button', { name: 'Buy lot' }).click()
    const buyConfirm = page.getByRole('dialog', { name: 'Buy this bundle lot?' })
    await expect(buyConfirm).toBeVisible()
    const [buyResponse] = await Promise.all([
      page.waitForResponse(
        (res) =>
          res.url().includes(`/api/lots/${created.id as string}/buy-now`) &&
          res.request().method() === 'POST',
      ),
      buyConfirm.getByRole('button', { name: /Buy lot · \$0\.25/ }).click(),
    ])
    expect(buyResponse.ok()).toBeTruthy()
    await waitForToast(page, /Bundle lot purchased/i)
    await expect(card).toBeHidden()
  })

  test('claims a completed quest, makes a branching choice, and declares/switches paths', async ({ ctx }) => {
    const trader = await ctx.createTrader()
    const { page } = ctx

    // Mark chapter 1 quest complete → claim reward in the UI.
    await ctx.testHelper('/quests', {
      profile_id: trader.id,
      quest_id: 'camp_1_1',
      status: 'completed',
    })
    await page.goto('/quests')
    await expect(page.getByRole('heading', { name: /Quests, Paths, Contracts/ })).toBeVisible()
    const claimCard = page.locator('[data-testid="quest-card"][data-quest="camp_1_1"]')
    await expect(claimCard).toBeVisible()
    await claimCard.getByRole('button', { name: 'Claim reward' }).click()
    const claimConfirm = page.getByRole('dialog', { name: /Claim rewards for “Take Your Seat”/ })
    await expect(claimConfirm).toBeVisible()
    const [claimResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/quests/camp_1_1/claim') && res.request().method() === 'POST',
      ),
      claimConfirm.getByRole('button', { name: 'Claim reward' }).click(),
    ])
    expect(claimResponse.ok()).toBeTruthy()
    await expect(claimConfirm).toBeHidden()

    // Advance to chapter 7 and make a choice on camp_7_3.
    await ctx.testHelper('/campaign', { profile_id: trader.id, chapter: 6 })
    await ctx.testHelper('/quests', {
      profile_id: trader.id,
      quest_id: 'camp_7_3',
      status: 'choice_required',
    })
    await page.goto('/quests')
    const choiceCard = page.locator('[data-testid="quest-card"][data-quest="camp_7_3"]')
    await expect(choiceCard).toBeVisible()
    await choiceCard.getByRole('button', { name: 'Make choice' }).click()
    const choiceModal = page.getByRole('dialog', { name: /Make your choice · / })
    await expect(choiceModal).toBeVisible()
    await choiceModal.locator('button[aria-pressed]').first().click()
    const [choiceResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/quests/camp_7_3/choose') && res.request().method() === 'POST',
      ),
      choiceModal.getByRole('button', { name: 'Confirm choice' }).click(),
    ])
    expect(choiceResponse.ok()).toBeTruthy()
    await expect(choiceModal).toBeHidden()

    // Complete through chapter 7 so paths unlock at chapter 8, then declare and switch.
    await ctx.testHelper('/campaign', { profile_id: trader.id, chapter: 7 })
    await page.goto('/quests?tab=paths')
    const architect = page.locator('[data-testid="path-card"][data-path="architect"]')
    await expect(architect).toBeVisible()
    await architect.getByRole('button', { name: 'Declare The Architect' }).click()
    const declareConfirm = page.getByRole('dialog', { name: 'Declare The Architect as your path?' })
    await expect(declareConfirm).toBeVisible()
    const [declareResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/paths/declare') && res.request().method() === 'POST',
      ),
      declareConfirm.getByRole('button', { name: 'Declare path' }).click(),
    ])
    expect(declareResponse.ok()).toBeTruthy()
    await expect(declareConfirm).toBeHidden()
    await expect(architect.getByText('Active path')).toBeVisible()

    const signal = page.locator('[data-testid="path-card"][data-path="signal"]')
    await signal.getByRole('button', { name: 'Change to The Signal' }).click()
    const switchConfirm = page.getByRole('dialog', { name: 'Change path to The Signal?' })
    await expect(switchConfirm).toBeVisible()
    const [switchResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/paths/declare') && res.request().method() === 'POST',
      ),
      switchConfirm.getByRole('button', { name: 'Change path' }).click(),
    ])
    expect(switchResponse.ok()).toBeTruthy()
    await expect(switchConfirm).toBeHidden()
    await expect(signal.getByText('Active path')).toBeVisible()
  })
})
