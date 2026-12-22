import { fileURLToPath } from 'node:url'

import type { Locator, Page } from '@playwright/test'

import { expect, gotoShell, test, waitForRouteReady, type TestCtx } from './helpers'

const BANANA_SKU = 'sticker-34_stack'
const WORLD_SEED = 730
const VISUAL_TRADER = 'Visual Trader'
const VISUAL_STYLE = fileURLToPath(new URL('./visual.css', import.meta.url))
const FIXED_NOW = new Date('2026-06-15T12:00:00.000Z')

const DESKTOP = { width: 1440, height: 900 }
const MOBILE = { width: 390, height: 844 }

test.describe('Visual regression snapshots', () => {
  test.use({ reducedMotion: 'reduce' })

  /** Reset to the deterministic seeded world so snapshots don't depend on spec order. */
  async function resetWorld(ctx: TestCtx): Promise<void> {
    const response = await ctx.operator.post('/api/operator/world/reset', {
      data: { confirm: 'RESET', seed: WORLD_SEED },
    })
    expect(response.ok(), `operator world reset failed: ${response.status()}`).toBeTruthy()
  }

  async function setup(ctx: TestCtx, options: Parameters<TestCtx['createTrader']>[0] = {}) {
    const { page } = ctx
    // Freeze Date.now (timers keep running) so client-side countdowns and
    // interpolated world clocks do not drift between screenshots.
    await page.clock.setFixedTime(FIXED_NOW)
    await resetWorld(ctx)
    const trader = await ctx.createTrader({
      name: VISUAL_TRADER,
      difficulty: 'standard',
      ...options,
    })
    return trader
  }

  async function settle(page: Page): Promise<void> {
    await waitForRouteReady(page)
    await expect(page.getByRole('status', { name: 'Loading page' })).toHaveCount(0)
    await expect(page.locator('.skeleton-shimmer')).toHaveCount(0)
    await page.evaluate(async () => {
      await document.fonts.ready
      const inViewport = Array.from(document.images).filter((img) => {
        const rect = img.getBoundingClientRect()
        return (
          rect.width > 0 &&
          rect.height > 0 &&
          rect.bottom >= 0 &&
          rect.top <= window.innerHeight &&
          rect.right >= 0 &&
          rect.left <= window.innerWidth
        )
      })
      await Promise.all(
        inViewport.map(
          (img) =>
            new Promise<void>((resolve) => {
              if (img.complete) {
                resolve()
                return
              }
              const done = () => resolve()
              img.addEventListener('load', done, { once: true })
              img.addEventListener('error', done, { once: true })
              window.setTimeout(done, 5_000)
            }),
        ),
      )
      await new Promise<void>((resolve) => {
        window.requestAnimationFrame(() => {
          window.requestAnimationFrame(() => resolve())
        })
      })
    })
  }

  async function dynamicMasks(page: Page, extra: Locator[] = []): Promise<Locator[]> {
    const masks = [...extra]
    for (const selector of [
      '[data-testid="countdown"]',
      '[data-testid="quest-tracker"]',
      '[data-testid="profile-created"]',
      '[aria-label^="Trade locked"]',
    ]) {
      const locator = page.locator(selector)
      if ((await locator.count()) > 0) {
        masks.push(locator)
      }
    }
    return masks
  }

  async function snap(
    page: Page,
    target: Page | Locator,
    name: string,
    extraMasks: Locator[] = [],
  ): Promise<void> {
    const mask = await dynamicMasks(page, extraMasks)
    await expect(target).toHaveScreenshot(name, {
      animations: 'disabled',
      caret: 'hide',
      mask,
      scale: 'css',
      stylePath: VISUAL_STYLE,
    })
  }

  test('profiles picker', async ({ ctx }) => {
    const { page } = ctx
    await page.clock.setFixedTime(FIXED_NOW)
    await resetWorld(ctx)
    const alpha = await ctx.post<{ profile: { id: string } }>('/api/profiles', {
      name: 'Visual Alpha',
      difficulty: 'casual',
    })
    ctx.created.push(alpha.profile.id)
    const beta = await ctx.post<{ profile: { id: string } }>('/api/profiles', {
      name: 'Visual Beta',
      difficulty: 'standard',
    })
    ctx.created.push(beta.profile.id)

    await page.setViewportSize(DESKTOP)
    await page.goto('/profiles')
    const section = page.locator('#profiles')
    await expect(page.getByRole('heading', { name: 'Choose your trader' })).toBeVisible()
    await expect(section.getByTestId('profile-card')).toHaveCount(2)
    await settle(page)
    await snap(page, section, 'profiles-picker-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, section, 'profiles-picker-mobile.png')
  })

  test('market catalog with seeded world', async ({ ctx }) => {
    const { page } = ctx
    await setup(ctx, {
      marketCents: 25_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5, costBasisCents: 60 }],
      goto: '/market',
    })
    await expect(page.getByRole('heading', { name: 'Best prices. Instant delivery' })).toBeVisible()
    await expect(page.getByTestId('market-grid')).toBeVisible()
    await expect(page.getByTestId('market-card').first()).toBeVisible()

    await page.setViewportSize(DESKTOP)
    await settle(page)
    await snap(page, page, 'market-catalog-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, page, 'market-catalog-mobile.png')
  })

  test('market detail (order book/order ticket)', async ({ ctx }) => {
    const { page } = ctx
    await setup(ctx, {
      marketCents: 25_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5, costBasisCents: 60 }],
      goto: '/market',
    })
    await gotoShell(page, `/market/${BANANA_SKU}`)
    await expect(page.getByRole('heading', { name: /Sticker \| Banana/ }).first()).toBeVisible()
    await expect(page.getByTestId('order-ticket')).toBeVisible()

    await page.setViewportSize(DESKTOP)
    await settle(page)
    await snap(page, page, 'market-detail-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, page, 'market-detail-mobile.png')
  })

  test('vault storefront', async ({ ctx }) => {
    const { page } = ctx
    await setup(ctx, {
      marketCents: 25_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5, costBasisCents: 60 }],
      goto: '/market',
    })
    await gotoShell(page, '/vault')
    await expect(page.getByRole('heading', { name: 'VAULT730' }).first()).toBeVisible()
    await expect(page.getByTestId('vault-card').first()).toBeVisible()

    await page.setViewportSize(DESKTOP)
    await settle(page)
    await snap(page, page, 'vault-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, page, 'vault-mobile.png')
  })

  test('inventory', async ({ ctx }) => {
    const { page } = ctx
    await setup(ctx, {
      marketCents: 25_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5, costBasisCents: 60 }],
      goto: '/market',
    })
    await gotoShell(page, '/inventory')
    await expect(page.getByRole('heading', { name: 'Inventory', exact: true })).toBeVisible()
    await expect(page.getByTestId('inventory-tile').first()).toBeVisible()

    await page.setViewportSize(DESKTOP)
    await settle(page)
    await snap(page, page, 'inventory-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, page, 'inventory-mobile.png')
  })

  test('trade workspace', async ({ ctx }) => {
    const { page } = ctx
    await setup(ctx, {
      marketCents: 25_000,
      vaultCents: 100_000,
      items: [{ sku: BANANA_SKU, quantity: 3, costBasisCents: 60 }],
      goto: '/trade',
    })
    await waitForRouteReady(page)
    await expect(page.getByRole('heading', { name: 'Trade', level: 1 })).toBeVisible()
    await expect(page.getByTestId('trade-grid').getByTestId('trade-item-card').first()).toBeVisible()
    await expect(page.getByTestId('trade-offer-bar')).toBeVisible()

    await page.setViewportSize(DESKTOP)
    await settle(page)
    await snap(page, page, 'trade-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, page, 'trade-mobile.png')
  })

  test('public office showcase', async ({ ctx }) => {
    const { page } = ctx
    const trader = await setup(ctx, {
      marketCents: 25_000,
      vaultCents: 50_000,
      items: [{ sku: BANANA_SKU, quantity: 5, costBasisCents: 60 }],
      goto: '/market',
    })
    await gotoShell(page, `/office/public/${trader.id}`)
    await expect(page.getByRole('heading', { name: `${trader.name}'s office` })).toBeVisible()
    await expect(page.getByTestId('public-profile-showcase')).toBeVisible()
    await expect(page.getByTestId('public-profile-showcase').getByText('Public trader profile')).toBeVisible()

    await page.setViewportSize(DESKTOP)
    await settle(page)
    await snap(page, page, 'public-office-showcase-desktop.png')

    await page.setViewportSize(MOBILE)
    await settle(page)
    await snap(page, page, 'public-office-showcase-mobile.png')
  })
})
