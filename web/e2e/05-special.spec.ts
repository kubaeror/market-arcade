import { OPERATOR_KEY, expect, test, waitForToast } from './helpers'

const VALUABLE_SKIN = 'skin-e8144faeae9f_bs_normal' // M4A4 | Neo-Noir (Battle-Scarred), ~$40.84 seed FVM

test.describe('Armory, Predictions, Credit, Office, News, Offline Report and Operator', () => {
  test('activates an Armory Pass and redeems a rotation offer', async ({ ctx }) => {
    const trader = await ctx.createTrader({ vaultCents: 5000, goto: '' })
    await ctx.testHelper('/armory', { profile_id: trader.id, credits: 60 })
    const { page } = ctx
    await page.goto('/armory')
    await expect(page.getByRole('heading', { name: 'Armory Passes' })).toBeVisible()

    const activate = page.getByRole('button', { name: /Activate pass — \$9\.99/ })
    await expect(activate).toBeEnabled()
    await activate.click()
    const passConfirm = page.getByRole('dialog', { name: 'Activate an Armory Pass?' })
    await expect(passConfirm).toBeVisible()
    const [passResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/armory/passes') && res.request().method() === 'POST',
      ),
      passConfirm.getByRole('button', { name: /Pay \$9\.99 & activate/ }).click(),
    ])
    expect(passResponse.ok()).toBeTruthy()
    await waitForToast(page, /Armory Pass active/i)

    // Redeem the first affordable rotation offer.
    await page.reload()
    await expect(page.getByTestId('armory-offer-card').first()).toBeVisible()
    const redeemButton = page
      .getByTestId('armory-offer-card')
      .getByRole('button', { name: /^Redeem · \d+ credits$/ })
      .first()
    await expect(redeemButton).toBeEnabled()
    await redeemButton.click()
    const redeemConfirm = page.getByRole('dialog', { name: /^Redeem .+\?$/ })
    await expect(redeemConfirm).toBeVisible()
    const [redeemResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().includes('/api/armory/offers/') && res.url().endsWith('/redeem'),
      ),
      redeemConfirm.getByRole('button', { name: /^Redeem · \d+ credits$/ }).click(),
    ])
    expect(redeemResponse.ok()).toBeTruthy()
    const doneModal = page.getByRole('dialog', { name: 'Armory redemption complete' })
    await expect(doneModal).toBeVisible()
    await doneModal.getByRole('button', { name: 'Done' }).click()
  })

  test('buys a position on a Vault Predictions market', async ({ ctx }) => {
    const trader = await ctx.createTrader({ vaultCents: 50_000, goto: '' })
    // Prediction markets are created by the deterministic tick hook.
    await ctx.testHelper('/ticks', { ticks: 6 })
    const list = await ctx.get<{ items: Array<{ market_id: string; status: string }> }>(
      '/api/predictions?status=all',
    )
    expect(list.items.length).toBeGreaterThan(0)
    const market = list.items.find((item) => ['open', 'active'].includes(item.status)) ?? list.items[0]
    const { page } = ctx
    await page.goto(`/predictions/${encodeURIComponent(market.market_id)}`)
    await expect(page.getByRole('heading', { name: 'Trade ticket' })).toBeVisible()

    const amount = page.getByPlaceholder('10.00')
    await amount.fill('5.00')
    const previewButton = page.getByRole('button', { name: /Preview buy YES/ })
    await expect(previewButton).toBeEnabled()
    await previewButton.click()
    const confirmButton = page.getByRole('button', { name: /^Confirm buy YES · \$/ })
    await expect(confirmButton).toBeEnabled()
    const [tradeResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/predictions/trade') && res.request().method() === 'POST',
      ),
      confirmButton.click(),
    ])
    expect(tradeResponse.ok()).toBeTruthy()
    await waitForToast(page, /Prediction trade filled/i)
    expect(trader.id).toBeTruthy()
  })

  test('borrows against collateral and repays the loan in full', async ({ ctx }) => {
    const trader = await ctx.createTrader({
      vaultCents: 10_000,
      items: [{ sku: VALUABLE_SKIN, quantity: 1 }],
      goto: '/credit',
    })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: /Borrow Vault Balance against your skins/ })).toBeVisible()
    await expect(page.getByText('No active loan').first()).toBeVisible()

    const collateral = page.getByRole('checkbox', { name: /Select M4A4 \| Neo-Noir.* as collateral/ })
    await expect(collateral).toBeVisible()
    await collateral.check()
    const amount = page
      .locator('label')
      .filter({ hasText: 'Borrow amount (USD)' })
      .locator('input')
      .first()
    await expect(amount).toBeVisible()
    await amount.fill('5.00')
    const borrowButton = page.getByRole('button', { name: 'Borrow $5.00' })
    await expect(borrowButton).toBeEnabled()
    const [borrowResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/credit/borrow') && res.request().method() === 'POST',
      ),
      borrowButton.click(),
    ])
    expect(borrowResponse.ok()).toBeTruthy()
    await waitForToast(page, /Credit disbursed/i)
    await expect(page.getByRole('heading', { name: 'Active loan' })).toBeVisible()

    // Repay the full payoff from Vault Balance.
    const repayButton = page.getByRole('button', { name: /Repay full \$/ })
    await expect(repayButton).toBeEnabled()
    const [repayResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/credit/repay') && res.request().method() === 'POST',
      ),
      repayButton.click(),
    ])
    expect(repayResponse.ok()).toBeTruthy()
    await waitForToast(page, /Loan repaid in full/i)
    await expect(page.getByText('No active loan').first()).toBeVisible()
    await expect(page.getByText('Active loan', { exact: true })).toHaveCount(0)
    expect(trader.id).toBeTruthy()
  })

  test('saves an Office furniture layout', async ({ ctx }) => {
    await ctx.createTrader({ goto: '/office' })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: /private office/ })).toBeVisible()
    await expect(page.getByText('Saved layout')).toBeVisible()

    await page.getByRole('tab', { name: 'Furniture' }).click()
    const unlockedOption = page
      .locator('button[aria-pressed="false"]:not([disabled])')
      .filter({ hasText: 'Owned' })
      .first()
    await expect(unlockedOption).toBeVisible()
    await unlockedOption.click()
    await expect(page.getByText('Unsaved changes')).toBeVisible()
    const [saveResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/office/layout') && res.request().method() === 'PUT',
      ),
      page.getByRole('button', { name: 'Save layout' }).click(),
    ])
    expect(saveResponse.ok()).toBeTruthy()
    await waitForToast(page, /Layout saved/i)
    await expect(page.getByText('Saved layout')).toBeVisible()
  })

  test('loads Newsroom front page, Global Tape and Gazette tabs', async ({ ctx }) => {
    await ctx.createTrader({ goto: '/news' })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: 'The market writes its own news.' })).toBeVisible()
    await expect(page.getByRole('tab', { name: /Front page/ })).toBeVisible()

    await page.getByRole('tab', { name: /Tape/ }).click()
    await expect(page).toHaveURL(/tab=tape/)
    await expect(page.getByRole('heading', { name: 'Global Tape' })).toBeVisible()
    await expect(page.getByText('Tape unavailable')).toHaveCount(0)

    await page.getByRole('tab', { name: /Gazette/ }).click()
    await expect(page).toHaveURL(/tab=gazette/)
    await expect(page.getByRole('heading', { name: 'The Vault Gazette archive' })).toBeVisible()
    await expect(page.getByText('Gazette archive unavailable')).toHaveCount(0)
  })

  test('changes world speed, catches up offline via fast-forward, and reviews the Offline Report details', async ({
    ctx,
  }) => {
    test.setTimeout(180_000)
    const trader = await ctx.createTrader({ goto: '/market' })
    const { page } = ctx
    await expect(
      page.getByRole('heading', { name: 'Market', exact: true }),
    ).toBeVisible()

    // World speed selector posts the chosen preset.
    await page.getByRole('button', { name: /World speed x1/ }).click()
    const [speedResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/world/speed') && res.request().method() === 'POST',
      ),
      page.getByRole('menuitemradio', { name: /^x25 / }).click(),
    ])
    expect(speedResponse.ok()).toBeTruthy()
    await expect(page.getByRole('button', { name: /World speed x25/ })).toBeVisible()

    // Leave the session, simulate 5 ticks of offline time, then resume.
    await page.getByRole('button', { name: new RegExp(`Profile menu for ${trader.name}`) }).click()
    await page.getByRole('menu', { name: 'Profile menu' }).getByRole('menuitem', { name: 'Leave session' }).click()
    await expect(page).toHaveURL(/\/profiles$/)
    await ctx.testHelper('/fast-forward', { ticks: 5 })

    const card = page.getByTestId('profile-card').filter({ hasText: trader.name })
    await expect(card).toBeVisible()
    await card.getByRole('button', { name: 'Play' }).click()
    await expect(page).toHaveURL(/\/market$/)

    // Catch-up runs and then surfaces the Offline Report modal.
    const report = page.getByRole('dialog', { name: /While you were away/ })
    await expect(report).toBeVisible({ timeout: 60_000 })
    await report.getByRole('button', { name: 'View details' }).click()
    await expect(page.locator('#offline-report-details')).toBeVisible()
    await expect(report.getByRole('button', { name: 'Hide details' })).toBeVisible()
    await report.getByRole('button', { name: 'Close', exact: true }).click()
    await expect(report).toBeHidden()
    // Selecting a profile starts a fresh session at x1.
    await expect(page.getByRole('button', { name: /World speed x1/ })).toBeVisible()
  })

  test('operator generates a voucher code and the player redeems it', async ({ ctx }) => {
    await ctx.createTrader({ goto: '/operator' })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: /World control, voucher codes/ })).toBeVisible()
    await page.getByPlaceholder('Bearer token').fill(OPERATOR_KEY)
    await page.getByRole('button', { name: 'Unlock Control Room' }).click()
    await expect(page.getByText('Operator key active (tab session)')).toBeVisible()

    await page.getByRole('tab', { name: 'Voucher codes' }).click()
    await expect(page.getByRole('heading', { name: 'Generate voucher code' })).toBeVisible()
    await page.locator('label').filter({ hasText: 'Face value (USD)' }).locator('input').fill('12.34')
    const [createResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/operator/codes') && res.request().method() === 'POST',
      ),
      page.getByRole('button', { name: 'Generate voucher code' }).click(),
    ])
    expect(createResponse.status()).toBe(201)
    const created = (await createResponse.json()) as { code: { code: string } }
    const code = created.code.code
    expect(code).toMatch(/^VAULT-/)

    // Redeem the generated code from the top bar.
    await page.getByRole('button', { name: /Redeem code/ }).first().click()
    const redeemModal = page.getByRole('dialog', { name: 'Redeem code' })
    await expect(redeemModal).toBeVisible()
    await redeemModal.getByPlaceholder('VAULT-XXXX-XXXX').fill(code)
    const [redeemResponse] = await Promise.all([
      page.waitForResponse(
        (res) => res.url().endsWith('/api/codes/redeem') && res.request().method() === 'POST',
      ),
      redeemModal.getByRole('button', { name: 'Redeem', exact: true }).click(),
    ])
    expect(redeemResponse.ok()).toBeTruthy()
    await expect(redeemModal.getByText('+$12.34')).toBeVisible()
    await expect(redeemModal.getByText(/Credited to your/)).toBeVisible()
    await redeemModal.getByRole('button', { name: 'Done' }).click()
  })
})
