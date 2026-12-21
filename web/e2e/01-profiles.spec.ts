import { expect, test, uniqueName } from './helpers'

test.describe('profiles, onboarding and shell', () => {
  test('creates a profile from the picker, dismisses onboarding and reopens the guide from the avatar menu', async ({
    page,
    ctx,
  }) => {
    const name = uniqueName('UI')
    await page.goto('/profiles')
    await expect(page.getByRole('heading', { name: 'Find your perfect skin' })).toBeVisible()
    await expect(page.getByPlaceholder('Find what to get…')).toBeVisible()

    await page.getByRole('button', { name: /New profile/i }).click()
    const dialog = page.getByRole('dialog', { name: /New trader profile/i })
    await expect(dialog).toBeVisible()
    await dialog.getByPlaceholder('e.g. NovaTrader').fill(name)
    await dialog.getByRole('radio', { name: /Casual/ }).click()
    await dialog.getByRole('button', { name: /Create & start/i }).click()

    await expect(page).toHaveURL(/\/market$/)
    const onboarding = page.getByRole('dialog', { name: 'Welcome to VAULT730 onboarding' })
    await expect(onboarding).toBeVisible()
    await expect(onboarding.getByText(/Welcome to VAULT730/i)).toBeVisible()
    await onboarding.getByRole('button', { name: 'Start trading' }).click()
    await expect(onboarding).toBeHidden()

    // Market shell loaded with balances and live chrome.
    await expect(
      page.getByRole('heading', { name: 'Best prices. Instant delivery' }),
    ).toBeVisible()
    await expect(page.getByRole('button', { name: /Open basket/i })).toBeVisible()
    await expect(page.locator('header a[href="/market"]').first()).toBeVisible()

    // Mint header Instant Sell CTA opens the shared sell-to-VAULT730 flow.
    const instantSell = page.getByRole('button', { name: /Instant Sell/i })
    await expect(instantSell).toBeVisible()
    await instantSell.click()
    const instantDialog = page.getByRole('dialog', { name: /Instant Sell/i })
    await expect(instantDialog).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(instantDialog).toBeHidden()

    // Reopen onboarding from the profile avatar menu.
    await page.getByRole('button', { name: new RegExp(`Profile menu for ${name}`) }).click()
    const menu = page.getByRole('menu', { name: 'Profile menu' })
    await expect(menu).toBeVisible()
    await menu.getByRole('menuitem', { name: 'Onboarding guide' }).click()
    await expect(onboarding).toBeVisible()
    await onboarding.getByRole('button', { name: 'Start trading' }).click()

    // Clean up the UI-created profile via operator retirement.
    const profiles = await ctx.operator.get('/api/profiles')
    const data = (await profiles.json()) as { items: Array<{ id: string; name: string }> }
    const created = data.items.find((item) => item.name === name)
    if (created) {
      await ctx.operator.post(`/api/operator/profiles/${created.id}/retire`, { data: {} })
    }
  })

  test('selects a profile and switches to another through the 409 replace confirmation', async ({ ctx }) => {
    const suffix = Date.now().toString(36).slice(-4)
    const firstName = `Alpha ${suffix}`
    const secondName = `Beta ${suffix}`
    const first = await ctx.post<{ profile: { id: string } }>('/api/profiles', {
      name: firstName,
      difficulty: 'casual',
    })
    ctx.created.push(first.profile.id)
    const second = await ctx.post<{ profile: { id: string } }>('/api/profiles', {
      name: secondName,
      difficulty: 'standard',
    })
    ctx.created.push(second.profile.id)

    const { page } = ctx
    await page.goto('/profiles')
    await expect(page.getByRole('heading', { name: 'Choose your trader' })).toBeVisible()

    const firstCard = page.getByTestId('profile-card').filter({ hasText: firstName })
    await firstCard.getByRole('button', { name: 'Play' }).click()
    await expect(page).toHaveURL(/\/market$/)
    const onboarding = page.getByRole('dialog', { name: 'Welcome to VAULT730 onboarding' })
    await expect(onboarding).toBeVisible()
    await onboarding.getByRole('button', { name: 'Start trading' }).click()

    // Switch profile from the avatar menu.
    await page.getByRole('button', { name: new RegExp(`Profile menu for ${firstName}`) }).click()
    await page.getByRole('menu', { name: 'Profile menu' }).getByRole('menuitem', { name: 'Switch profile' }).click()
    await expect(page).toHaveURL(/\/profiles$/)

    const secondCard = page.getByTestId('profile-card').filter({ hasText: secondName })
    await secondCard.getByRole('button', { name: 'Play' }).click()

    // 409 session_active surfaces the explicit replace confirmation.
    const switchDialog = page.getByRole('dialog', { name: 'Switch profile' })
    await expect(switchDialog).toBeVisible()
    await expect(switchDialog.getByText(firstName)).toBeVisible()
    await expect(switchDialog.getByText(secondName).first()).toBeVisible()
    await switchDialog.getByRole('button', { name: /End session & switch/i }).click()
    await expect(page).toHaveURL(/\/market$/)

    // The second profile is now active; dismiss its one-time onboarding.
    await expect(onboarding).toBeVisible()
    await onboarding.getByRole('button', { name: 'Start trading' }).click()
    await expect(page.getByRole('button', { name: new RegExp(`Profile menu for ${secondName}`) })).toBeVisible()
    await expect(switchDialog).toBeHidden()
  })
})
