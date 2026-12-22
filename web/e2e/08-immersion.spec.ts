import { expect, test, waitForRouteReady } from './helpers'

test.describe('Immersion, onboarding tour and public showcase', () => {
  test('replays the first-steps tour from the profile menu and dismisses it', async ({ ctx }) => {
    const trader = await ctx.createTrader({ goto: '/market' })
    const { page } = ctx
    await waitForRouteReady(page)
    await page.getByRole('button', { name: new RegExp(`Profile menu for ${trader.name}`) }).click()
    const menu = page.getByRole('menu', { name: 'Profile menu' })
    await expect(menu).toBeVisible()
    await menu.getByRole('menuitem', { name: 'First-steps tour' }).click()
    const tour = page.getByTestId('first-steps-tour')
    await expect(tour).toBeVisible()
    await expect(tour.getByText('Welcome to the desk')).toBeVisible()
    await tour.getByRole('button', { name: 'Next' }).click()
    await expect(tour.getByText('Two separate balances')).toBeVisible()
    await tour.getByRole('button', { name: 'Skip tour' }).click()
    await expect(tour).toBeHidden()
  })

  test('public profile showcase renders titles/stats and recent showcase shell', async ({ ctx }) => {
    const trader = await ctx.createTrader({ goto: '/market' })
    const { page } = ctx
    await waitForRouteReady(page)
    await page.goto(`/office/public/${trader.id}`)
    await expect(page.getByRole('heading', { name: `${trader.name}'s office` })).toBeVisible()
    const showcase = page.getByTestId('public-profile-showcase')
    await expect(showcase).toBeVisible()
    await expect(showcase.getByText('Public trader profile')).toBeVisible()
    await expect(showcase.getByText(/No titles earned yet/)).toBeVisible()
    await expect(showcase.getByText('Net worth')).toBeVisible()
  })
})
