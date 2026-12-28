import AxeBuilder from '@axe-core/playwright'
import type { Page, Response as PlaywrightResponse } from '@playwright/test'

import {
  expect,
  expectNoHorizontalOverflow,
  gotoShell,
  test,
  waitForRouteReady,
} from './helpers'

const CHEAP_CASE = 'gcase_0072'
const CHEAP_CASE_NAME = 'Double Digits'
const HEATWAVE_CASE = 'gcase_0032'
const EXPENSIVE_CASE = 'gcase_0023'
const LOCKED_EVENT_CASE = 'gcase_0034'
const BANANA_STACK = 'sticker-34_stack'
const FAVORITE_TARGET = 'skin-00b8673938d7_bs_stattrak'

function requestJson(response: PlaywrightResponse): Record<string, unknown> | null {
  try {
    const value: unknown = response.request().postDataJSON()
    return value != null && typeof value === 'object'
      ? (value as Record<string, unknown>)
      : null
  } catch {
    return null
  }
}

function displayUsd(cents: number): string {
  return `$${(cents / 100).toLocaleString('en-US', {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  })}`
}

function displayPercent(bps: number): string {
  return `${(bps / 100).toFixed(2)}%`
}

function waitForPost(
  page: Page,
  path: string,
  predicate?: (body: Record<string, unknown>) => boolean,
): Promise<PlaywrightResponse> {
  return page.waitForResponse((response) => {
    if (response.request().method() !== 'POST' || !response.url().endsWith(path)) {
      return false
    }
    if (!predicate) {
      return true
    }
    const body = requestJson(response)
    return body != null && predicate(body)
  })
}

function waitForGet(page: Page, path: string, predicate?: (url: URL) => boolean): Promise<PlaywrightResponse> {
  return page.waitForResponse((response) => {
    if (response.request().method() !== 'GET') {
      return false
    }
    const url = new URL(response.url())
    if (url.pathname !== path) {
      return false
    }
    return predicate ? predicate(url) : true
  })
}

async function revealAllCaseOutcomes(page: Page, expected: number): Promise<void> {
  const skip = page.getByRole('button', { name: 'Skip reveal' })
  if (await skip.isVisible().catch(() => false)) {
    await skip.click()
  }
  // Outcomes are SKU-grouped cards: singles render `game-outcome` (count 1),
  // duplicates render `game-outcome-group` with their data-count.
  await expect
    .poll(async () =>
      page.evaluate(() => {
        const singles = document.querySelectorAll('[data-testid="game-outcome"]').length
        const groups = Array.from(document.querySelectorAll('[data-testid="game-outcome-group"]'))
        return singles + groups.reduce((sum, group) => sum + Number(group.getAttribute('data-count') ?? '0'), 0)
      }),
    )
    .toBe(expected)
}

test.describe('VAULT730 Games Arcade full-catalog flows', () => {
  test('hub, case browser filters, bulk open, result actions, preferences, history and notification link', async ({
    ctx,
  }) => {
    test.setTimeout(240_000)
    const trader = await ctx.createTrader({ vaultCents: 500_000, goto: '/games' })
    const { page } = ctx

    await expect(page.getByRole('heading', { name: 'Games Arcade' })).toBeVisible()
    await expect(page.getByTestId('season-countdown')).toHaveText(/\d+d \d+h|\d{2}:\d{2}/)
    await expect(page.getByTestId('case-of-day')).toBeVisible()
    for (const href of [
      '/games/upgrader',
      '/games/battles',
      '/games/progression',
      '/games/leaderboards',
      '/games/cases',
      '/games/history',
    ]) {
      await expect(page.locator(`a[href="${href}"]`).first()).toBeVisible()
    }
    await expect(page.getByText('VAULT730 Arcade')).toBeVisible()

    await page.getByRole('link', { name: /Browse all cases/ }).click()
    await expect(page.getByRole('heading', { name: 'Game cases' })).toBeVisible()
    await expect(page.getByText('Showing 100 of 100 cases')).toBeVisible()
    await expect(page.getByTestId('game-case-card')).toHaveCount(100)
    await expect(page.getByTestId('game-case-card').first()).toBeVisible()
    await expect(page.locator('[data-testid="game-case-card"]').first().getByText(/Reference EV/)).toBeVisible()
    await expect(page.locator('[data-testid="game-case-card"]').first().getByText(/RTP/)).toBeVisible()

    const seasonalOverview = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('family') === 'seasonal',
    )
    await page.getByLabel('Family').selectOption('seasonal')
    await seasonalOverview
    await expect(page).toHaveURL(/family=seasonal/)
    await expect(page.getByText('Showing 20 of 100 cases')).toBeVisible()
    await expect(page.locator('[data-testid="game-case-card"][data-family="seasonal"]')).toHaveCount(20)

    const mythicOverview = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('rarity') === 'mythic',
    )
    await page.getByLabel('Rarity').selectOption('mythic')
    await mythicOverview
    await expect(page.getByText('Showing 3 of 100 cases')).toBeVisible()
    await expect(page.locator('[data-testid="game-case-card"][data-rarity="mythic"]')).toHaveCount(3)

    const mixedOverview = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('pool_type') === 'mixed',
    )
    await page.getByLabel('Pool type').selectOption('mixed')
    await mixedOverview
    await expect(page.getByText('Showing 2 of 100 cases')).toBeVisible()

    const lockedOverview = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('available') === 'false',
    )
    await page.getByLabel('Availability').selectOption('false')
    await lockedOverview
    await expect(page.getByText('Showing 1 of 100 cases')).toBeVisible()
    await expect(page.getByTestId('game-case-card')).toHaveAttribute('data-case-id', 'gcase_0042')
    await expect(page.getByText('Locked · Off-season rotation').first()).toBeVisible()

    // Event-tag filtering uses the exact server query key and shows the gated case.
    const eventOverview = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('event_tag') === 'world_event:content_update',
    )
    await page.goto('/games/cases')
    await page.getByLabel('Event tag').fill('world_event:content_update')
    await eventOverview
    await expect(page.getByText('Showing 1 of 100 cases')).toBeVisible()
    await expect(page.getByTestId('game-case-card')).toHaveAttribute('data-case-id', 'gcase_0029')
    await expect(page.getByText('Locked · Off-season rotation').first()).toBeVisible()
    await expect(page.locator('[data-testid="game-case-card"]').getByText('Event: world_event:content_update')).toBeVisible()

    // Sort by price descending through the strict filter/sort toolbar.
    await page.goto('/games/cases')
    const priceAsc = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('sort') === 'price' && url.searchParams.get('order') === 'asc',
    )
    await page.getByLabel('Sort').selectOption('price')
    await priceAsc
    const priceDesc = waitForGet(page, '/api/games/overview', (url) =>
      url.searchParams.get('sort') === 'price' && url.searchParams.get('order') === 'desc',
    )
    await page.getByLabel('Order').selectOption('desc')
    await priceDesc
    await expect(page.getByTestId('game-case-card').first()).toHaveAttribute('data-case-id', 'gcase_0069')
    await expect(page.getByText('Showing 100 of 100 cases')).toBeVisible()

    // Case detail: qty 5 bulk open, resolved outcomes, Keep, batch sell below, single sell.
    await page.goto(`/games/cases/${CHEAP_CASE}`)
    await expect(page.getByRole('heading', { name: CHEAP_CASE_NAME })).toBeVisible()
    await expect(page.getByTestId('game-case-open-panel')).toBeVisible()
    await expect(page.getByTestId('game-ev-calculator')).toBeVisible()
    await expect(page.getByTestId('game-ev-calculator').getByText('Reference EV × 1')).toBeVisible()

    const qtyInput = page.getByRole('textbox', { name: 'Open quantity' })
    await qtyInput.fill('5')
    await expect(page.getByTestId('game-total-cost')).toHaveText('$1.40')
    const openFive = waitForPost(page, `/api/games/cases/${CHEAP_CASE}/open`, (body) => body.qty === 5)
    await page.getByRole('button', { name: /Open case · \$1\.40/ }).click()
    const openFiveResponse = await openFive
    expect(openFiveResponse.ok()).toBeTruthy()
    const openFiveBody = (await openFiveResponse.json()) as {
      qty: number
      outcomes: Array<{ sku: string }>
    }
    expect(openFiveBody.qty).toBe(5)
    expect(openFiveBody.outcomes).toHaveLength(5)
    await expect(page.getByTestId('game-open-result')).toBeVisible()
    await expect(page.getByTestId('game-open-result')).toContainText(`Opened 5 cases · ${CHEAP_CASE_NAME}`)
    await revealAllCaseOutcomes(page, 5)
    for (const group of await page.getByTestId('game-outcome-expand').all()) {
      await group.click()
    }
    const renderedOutcomeSkus = await page
      .locator('[data-testid="game-outcome"], [data-testid="game-outcome-detail"]')
      .evaluateAll((nodes) => nodes.map((node) => node.getAttribute('data-sku')))
    expect(renderedOutcomeSkus.sort()).toEqual(
      openFiveBody.outcomes.map((outcome) => outcome.sku).sort(),
    )
    for (const outcome of await page
      .locator('[data-testid="game-outcome"], [data-testid="game-outcome-group"]')
      .all()) {
      await expect(outcome.locator('p').first()).not.toBeEmpty()
      await expect(outcome.locator('img')).toHaveCount(1)
    }

    // Keep keeps results in inventory without a server mutation.
    await page.getByRole('button', { name: 'Keep' }).click()
    await expect(page.getByTestId('game-results-kept')).toContainText('Results kept in inventory')

    // Repeat last creates another result batch; then batch Sell all below $X previews + confirms.
    const repeatOpen = waitForPost(page, `/api/games/cases/${CHEAP_CASE}/open`, (body) => body.qty === 5)
    await page.getByRole('button', { name: 'Repeat last ×5' }).click()
    expect((await repeatOpen).ok()).toBeTruthy()
    await revealAllCaseOutcomes(page, 5)

    await page.getByRole('button', { name: 'Sell all below $X' }).click()
    const batchDialog = page.getByRole('dialog', { name: 'Sell all below $X' })
    await expect(batchDialog).toBeVisible()
    const batchPreview = waitForPost(
      page,
      '/api/games/result-actions/sell-to-vault/preview',
      (body) => body.threshold_cents === 100_000 && Array.isArray(body.items) && body.items.length === 5,
    )
    await batchDialog.getByLabel('Threshold ($)').fill('1000')
    const batchPreviewResponse = await batchPreview
    expect(batchPreviewResponse.ok()).toBeTruthy()
    const batchPreviewBody = (await batchPreviewResponse.json()) as {
      selected_count: number
      can_execute: boolean
      lines: Array<{ selected: boolean; sku?: string; item_id: string }>
    }
    expect(batchPreviewBody.lines).toHaveLength(5)
    expect(batchPreviewBody.selected_count).toBe(5)
    expect(batchPreviewBody.lines.every((line) => line.selected)).toBeTruthy()
    expect(batchPreviewBody.can_execute).toBeTruthy()
    const batchGroupCount = new Set(
      batchPreviewBody.lines.map((line) => line.sku || line.item_id),
    ).size
    await expect(batchDialog.getByTestId('game-sell-line')).toHaveCount(batchGroupCount)
    await expect(batchDialog.getByTestId('game-batch-sell-total')).toContainText('Total proceeds')
    const batchExecute = waitForPost(
      page,
      '/api/games/result-actions/sell-to-vault',
      (body) => Array.isArray(body.items) && body.items.length === 5 && body.threshold_cents === 100_000,
    )
    await batchDialog.getByRole('button', { name: 'Confirm sell' }).click()
    const batchExecuteResponse = await batchExecute
    expect(batchExecuteResponse.ok()).toBeTruthy()
    const batchExecuteBody = (await batchExecuteResponse.json()) as {
      sold: Array<{ item_id: string }>
      skipped: unknown[]
    }
    expect(batchExecuteBody.sold).toHaveLength(5)
    expect(batchExecuteBody.skipped).toHaveLength(0)
    await expect(batchDialog.getByTestId('game-result-sell-success')).toContainText('Batch sale complete')
    await batchDialog.getByRole('button', { name: 'Done' }).click()
    await expect(batchDialog).toBeHidden()

    // Single open then single Sell to VAULT preview + confirm through existing buyback.
    await qtyInput.fill('1')
    await expect(page.getByTestId('game-total-cost')).toHaveText('$0.28')
    const openOne = waitForPost(page, `/api/games/cases/${CHEAP_CASE}/open`, (body) => body.qty === 1)
    await page.getByRole('button', { name: /Open case · \$0\.28/ }).click()
    expect((await openOne).ok()).toBeTruthy()
    await revealAllCaseOutcomes(page, 1)
    const singlePreview = waitForPost(page, '/api/vault/buyback/preview')
    await page.getByRole('button', { name: 'Sell to VAULT', exact: true }).click()
    const singlePreviewResponse = await singlePreview
    expect(singlePreviewResponse.ok()).toBeTruthy()
    const singleDialog = page.getByRole('dialog', { name: 'Sell to VAULT' })
    await expect(singleDialog).toBeVisible()
    await expect(singleDialog.getByTestId('game-single-sell-total')).not.toHaveText('—')
    const singleExecute = waitForPost(page, '/api/vault/buyback')
    await singleDialog.getByRole('button', { name: 'Confirm sell' }).click()
    expect((await singleExecute).ok()).toBeTruthy()
    await expect(singleDialog.getByTestId('game-single-sell-success')).toContainText('Sale complete')
    await singleDialog.getByRole('button', { name: 'Done' }).click()
    await expect(singleDialog).toBeHidden()

    // Favorite + preferences persist across reload; explicit fields save via idempotent PATCH.
    const favoritePatch = page.waitForResponse(
      (response) =>
        response.url().endsWith('/api/games/preferences') &&
        response.request().method() === 'PATCH',
    )
    await page.getByTestId('game-detail-favorite').click()
    expect((await favoritePatch).ok()).toBeTruthy()
    await expect(page.getByTestId('game-detail-favorite')).toHaveAttribute('aria-pressed', 'true')

    const preferences = page.getByTestId('game-preferences-panel')
    await expect(preferences).toBeVisible()
    await preferences.getByLabel('Favorite target SKUs').fill(FAVORITE_TARGET)
    await preferences.getByLabel('Default battle mode').selectOption('underdog')
    await preferences.getByLabel('Auto-sell threshold ($)').fill('25')
    const savePreferences = page.waitForResponse(
      (response) =>
        response.url().endsWith('/api/games/preferences') &&
        response.request().method() === 'PATCH',
    )
    await preferences.getByRole('button', { name: 'Save preferences' }).click()
    const savedPreferences = await savePreferences
    expect(savedPreferences.ok()).toBeTruthy()
    const savedBody = (await savedPreferences.json()) as {
      favorite_case_ids: string[]
      favorite_target_skus: string[]
      default_battle_mode: string
      auto_sell_threshold_cents: number | null
    }
    expect(savedBody.favorite_case_ids).toContain(CHEAP_CASE)
    expect(savedBody.favorite_target_skus).toContain(FAVORITE_TARGET)
    expect(savedBody.default_battle_mode).toBe('underdog')
    expect(savedBody.auto_sell_threshold_cents).toBe(2_500)

    await page.reload()
    await expect(page.getByTestId('game-case-detail-card')).toBeVisible()
    await expect(page.getByTestId('game-detail-favorite')).toHaveAttribute('aria-pressed', 'true')
    const reloadedPreferences = page.getByTestId('game-preferences-panel')
    await expect(reloadedPreferences.getByLabel('Favorite case IDs')).toHaveValue(CHEAP_CASE)
    await expect(reloadedPreferences.getByLabel('Favorite target SKUs')).toHaveValue(FAVORITE_TARGET)
    await expect(reloadedPreferences.getByLabel('Default battle mode')).toHaveValue('underdog')
    await expect(reloadedPreferences.getByLabel('Auto-sell threshold ($)')).toHaveValue('25.00')

    // Game notification deep links to history, which shows records/stats/feed and replay.
    await page.getByRole('button', { name: /^Notifications/ }).click()
    const notifications = page.getByRole('dialog', { name: 'Notification center' })
    await expect(notifications).toBeVisible()
    const caseNotification = notifications
      .getByRole('button', { name: /Game cases opened/ })
      .first()
    await expect(caseNotification).toContainText('Open game history')
    await caseNotification.click()
    await expect(page).toHaveURL(/\/games\/history$/)

    await expect(page.getByRole('heading', { name: /Game history & feed/ })).toBeVisible()
    await expect(page.getByTestId('game-stats-panel')).toBeVisible()
    await expect(page.getByTestId('game-stats-panel').getByText('Cases opened', { exact: true })).toBeVisible()
    await expect(page.getByTestId('game-stats-panel').getByText('11', { exact: true }).first()).toBeVisible()
    await expect(page.getByTestId('game-history-record')).toHaveCount(3)
    await expect(page.locator('[data-testid="game-history-record"][data-kind="case_open"]')).toHaveCount(3)
    await expect(page.getByTestId('game-feed-panel')).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Live drop feed' })).toBeVisible()
    await page.getByRole('button', { name: /Replay game_/ }).first().click()
    const replayDialog = page.getByRole('dialog', { name: 'Replay game record' })
    await expect(replayDialog).toBeVisible()
    const replayPanel = replayDialog.getByTestId('game-replay-panel')
    await expect(replayPanel).toHaveAttribute('data-kind', 'case_open')
    await expect(replayPanel).toContainText('Deterministic audit trail')
    await replayDialog.getByRole('button', { name: 'Close dialog' }).click()
    await expect(replayDialog).toBeHidden()

    // Favorites-only filter merges persisted favorite IDs client-side.
    await page.goto('/games/cases?favorites=1')
    await expect(page.getByText('Showing 1 of 100 cases')).toBeVisible()
    const favoriteCard = page.getByTestId('game-case-card')
    await expect(favoriteCard).toHaveCount(1)
    await expect(favoriteCard).toHaveAttribute('data-case-id', CHEAP_CASE)
    await expect(favoriteCard).toHaveAttribute('data-favorite', 'true')
    expect(trader.id).toBeTruthy()
  })

  test('case detail disables opening for insufficient funds and locked event cases', async ({
    ctx,
  }) => {
    await ctx.createTrader({ goto: `/games/cases/${EXPENSIVE_CASE}` })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: 'Eclectic Collection' })).toBeVisible()
    await page.getByRole('textbox', { name: 'Open quantity' }).fill('100')
    await expect(page.getByTestId('game-total-cost')).toHaveText('$9,110.00')
    await expect(page.getByRole('button', { name: 'Open case (insufficient funds)' })).toBeDisabled()
    await expect(page.getByText(/Insufficient Vault balance/)).toBeVisible()

    await page.goto(`/games/cases/${LOCKED_EVENT_CASE}`)
    await expect(page.getByRole('heading', { name: 'Midsummer Operator' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Open case (unavailable)' })).toBeDisabled()
    await expect(page.getByText(/Locked · Event inactive/).first()).toBeVisible()
    await expect(page.getByText('Event: world_event:major').first()).toBeVisible()
  })

  test('upgrader stake, target preview, single execute, replay, ladder preview and new target', async ({
    ctx,
  }) => {
    test.setTimeout(240_000)
    await ctx.createTrader({
      items: [{ sku: BANANA_STACK, quantity: 5 }],
      goto: '/games/upgrader',
    })
    const { page } = ctx
    await expect(page.getByRole('heading', { name: 'Upgrader', exact: true })).toBeVisible()
    await expect(page.getByTestId('upgrader-stake-units')).toHaveText('0 / 20 units')
    await expect(page.getByTestId('upgrader-ladder-copy')).toContainText('All steps must win in order')
    await expect(page.getByTestId('upgrader-ladder-copy')).toContainText('forfeits the stake')
    await expect(page.getByTestId('upgrader-ladder-copy')).toContainText('There is no stop or cash-out')

    const stackQty = page.getByLabel('Stake quantity for Sticker | Banana')
    await expect(stackQty).toBeVisible()
    await stackQty.fill('1')
    await expect(page.getByTestId('upgrader-stake-units')).toHaveText('1 / 20 units')
    await expect(page.getByTestId('upgrader-selected-line')).toContainText('Sticker | Banana')

    const x2Targets = waitForPost(page, '/api/games/upgrader/targets', (body) => body.preset === 'x2')
    await page.getByRole('button', { name: '×2', exact: true }).click()
    const x2TargetsResponse = await x2Targets
    expect(x2TargetsResponse.ok()).toBeTruthy()
    const x2TargetsBody = (await x2TargetsResponse.json()) as {
      items: Array<{ sku: string; name: string; expected_value_cents: number }>
    }
    const firstTarget = x2TargetsBody.items[0]
    expect(firstTarget).toBeTruthy()
    await expect(page.getByTestId('upgrader-target-row').first()).toHaveAttribute('data-sku', firstTarget.sku)
    await expect(page.getByTestId('upgrader-target-row').first()).toContainText(firstTarget.name)

    const firstPreview = waitForPost(page, '/api/games/upgrader/preview', (body) =>
      body.target_sku === firstTarget.sku,
    )
    await page.getByRole('button', { name: `Use target: ${firstTarget.name}` }).click()
    const firstPreviewResponse = await firstPreview
    expect(firstPreviewResponse.ok()).toBeTruthy()
    const firstPreviewBody = (await firstPreviewResponse.json()) as {
      valid: boolean
      preview?: {
        stake_value_cents: number
        steps: Array<{
          chance_bps: number
          raw_chance_bps: number
          target_expected_value_cents: number
        }>
      }
    }
    expect(firstPreviewBody.valid).toBeTruthy()
    const firstStep = firstPreviewBody.preview?.steps[0]
    expect(firstStep).toBeTruthy()
    const singleStakeCents = firstPreviewBody.preview?.stake_value_cents ?? 0
    const singleChanceBps = firstStep?.chance_bps ?? 0
    expect(singleStakeCents).toBeGreaterThan(0)
    expect(firstStep?.target_expected_value_cents ?? 0).toBeGreaterThan(singleStakeCents)
    expect(singleChanceBps).toBeGreaterThan(0)
    await expect(page.getByTestId('upgrader-preview-stake')).toHaveText(displayUsd(singleStakeCents))
    await expect(page.getByTestId('upgrader-preview-target')).toHaveText(
      displayUsd(firstStep?.target_expected_value_cents ?? 0),
    )
    await expect(page.getByTestId('upgrader-preview-chance')).toHaveText(
      displayPercent(singleChanceBps),
    )
    await expect(page.getByTestId('upgrader-preview-raw-chance')).toHaveText(
      displayPercent(firstStep?.raw_chance_bps ?? 0),
    )
    await expect(page.getByTestId('upgrader-preview-cumulative-chance')).toHaveText(
      displayPercent(singleChanceBps),
    )
    await expect(page.getByTestId('upgrader-preview-cumulative-ev')).not.toHaveText('—')
    await expect(page.getByRole('progressbar', { name: 'Capped win chance' })).toBeVisible()
    await expect(page.getByTestId('upgrader-preview-step')).toHaveCount(1)
    await expect(page.getByTestId('upgrader-ladder-step-preview')).toHaveCount(1)

    const executeSingle = waitForPost(page, '/api/games/upgrader/execute')
    await page.getByRole('button', { name: 'Execute upgrade' }).click()
    const executeSingleResponse = await executeSingle
    expect(executeSingleResponse.ok()).toBeTruthy()
    const executeSingleBody = (await executeSingleResponse.json()) as {
      won: boolean
      delivered: unknown | null
    }
    const resultSection = page.getByTestId('upgrader-result')
    await expect(resultSection).toBeVisible()
    await expect(resultSection).toHaveAttribute('data-won', String(executeSingleBody.won))
    await expect(resultSection.getByRole('heading', { name: executeSingleBody.won ? 'Upgrade won' : 'Upgrade lost' })).toBeVisible()
    if (executeSingleBody.won) {
      await expect(resultSection.getByTestId('game-result-actions')).toBeVisible()
      await expect(resultSection.getByTestId('game-outcome')).toHaveCount(1)
    } else {
      await expect(resultSection.getByText(/No item delivered/)).toBeVisible()
    }

    await resultSection.getByRole('button', { name: 'Replay' }).click()
    const replayDialog = page.getByRole('dialog', { name: 'Replay upgrade' })
    await expect(replayDialog).toBeVisible()
    const replayPanel = replayDialog.getByTestId('game-replay-panel')
    await expect(replayPanel).toHaveAttribute('data-kind', 'upgrade')
    await expect(replayPanel).toContainText('Step 1')
    await replayDialog.getByRole('button', { name: 'Close dialog' }).click()
    await expect(replayDialog).toBeHidden()

    // New upgrade keeps the selected target while clearing the stake selection.
    await resultSection.getByRole('button', { name: 'New upgrade with same target' }).click()
    await expect(resultSection).toBeHidden()
    await expect(page.getByTestId('upgrader-selected-line')).toHaveCount(0)
    const keptStep = page.getByTestId('upgrader-ladder-step').first()
    await expect(keptStep).toHaveAttribute('data-target-sku', firstTarget.sku)
    await expect(keptStep).toContainText(firstTarget.name)

    // Ladder: stake 1, add step 2, choose a higher target via ×5 preset and verify cumulative preview.
    await stackQty.fill('1')
    // Restoring the same stake/target may be served from the preview query
    // cache, so assert the rendered preview instead of requiring a new POST.
    await expect(page.getByTestId('upgrader-preview-chance')).toHaveText(
      displayPercent(singleChanceBps),
    )
    await page.getByRole('button', { name: 'Add step' }).click()
    await expect(page.getByTestId('upgrader-ladder-step')).toHaveCount(2)
    await expect(page.getByTestId('upgrader-ladder-step').nth(1)).toHaveAttribute('data-active', 'true')
    const x5Targets = waitForPost(page, '/api/games/upgrader/targets', (body) => body.preset === 'x5')
    await page.getByRole('button', { name: '×5', exact: true }).click()
    const x5TargetsResponse = await x5Targets
    expect(x5TargetsResponse.ok()).toBeTruthy()
    const x5TargetsBody = (await x5TargetsResponse.json()) as {
      items: Array<{ sku: string; name: string; expected_value_cents: number }>
    }
    const secondTarget = x5TargetsBody.items[0]
    expect(secondTarget).toBeTruthy()
    const ladderPreview = waitForPost(page, '/api/games/upgrader/preview', (body) => {
      const steps = body.steps
      return (
        Array.isArray(steps) &&
        steps.length === 2 &&
        (steps[1] as { target_sku?: string }).target_sku === secondTarget.sku
      )
    })
    await page.getByRole('button', { name: `Use target: ${secondTarget.name}` }).click()
    const ladderPreviewResponse = await ladderPreview
    expect(ladderPreviewResponse.ok()).toBeTruthy()
    const ladderPreviewBody = (await ladderPreviewResponse.json()) as {
      valid: boolean
      preview?: {
        stake_value_cents: number
        cumulative_success_bps: number
        cumulative_expected_prize_value_cents: number
        steps: Array<{ step: number; target_name: string; chance_bps: number }>
      }
    }
    expect(ladderPreviewBody.valid).toBeTruthy()
    expect(ladderPreviewBody.preview?.steps).toHaveLength(2)
    expect(ladderPreviewBody.preview?.cumulative_success_bps).toBeLessThan(singleChanceBps)
    await expect(page.getByTestId('upgrader-preview-step')).toHaveCount(2)
    await expect(page.getByTestId('upgrader-preview-cumulative-chance')).not.toHaveText(
      displayPercent(singleChanceBps),
    )
    await expect(page.getByTestId('upgrader-preview-cumulative-ev')).not.toHaveText('—')
    await expect(page.getByTestId('upgrader-ladder-step')).toHaveCount(2)
    await expect(page.getByTestId('upgrader-ladder-step').nth(0)).toContainText(firstTarget.name)
    await expect(page.getByTestId('upgrader-ladder-step').nth(1)).toContainText(secondTarget.name)
    await expect(page.getByRole('button', { name: 'Execute 2-step plan' })).toBeEnabled()
    await expect(page.getByText(/All steps must win in order/)).toBeVisible()
  })

  test('case battles initialize bots, quote, execute underdog 3-way, reveal, replay and rematch', async ({
    ctx,
  }) => {
    test.setTimeout(240_000)
    const trader = await ctx.createTrader({ vaultCents: 100_000, goto: '' })
    // Fresh full worlds start with no bots; process one tick to initialize the
    // deterministic seeded bot ecosystem with Vault funds and weekly budgets.
    await ctx.testHelper('/ticks', { ticks: 1 })
    const { page } = ctx
    await gotoShell(page, '/games/battles')
    await waitForRouteReady(page)
    await expect(page.getByRole('heading', { name: 'Case Battles' })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Highest' })).toHaveAttribute('aria-pressed', 'true')
    await expect(page.getByRole('button', { name: '1v1' })).toHaveAttribute('aria-pressed', 'true')

    const search = page.getByRole('searchbox', { name: 'Search cases' })
    await search.fill(CHEAP_CASE)
    const cheapOption = page.locator(
      `[data-testid="battle-case-option"][data-case-id="${CHEAP_CASE}"]`,
    )
    await expect(cheapOption).toBeVisible()
    const firstQuote = waitForPost(
      page,
      '/api/games/battles/quote',
      (body) =>
        Array.isArray(body.case_ids) &&
        (body.case_ids as string[]).length === 1 &&
        (body.case_ids as string[])[0] === CHEAP_CASE &&
        body.mode === 'highest' &&
        body.opponents === 1,
    )
    await cheapOption.getByRole('button', { name: /^Add to battle/ }).click()
    const firstQuoteResponse = await firstQuote
    expect(firstQuoteResponse.ok()).toBeTruthy()
    const firstQuoteBody = (await firstQuoteResponse.json()) as {
      valid: boolean
      can_execute: boolean
      entry_fee_cents: number
      selected_bots: Array<{ vault_balance_cents: number; weekly_budget_remaining_cents: number }>
    }
    expect(firstQuoteBody.valid).toBeTruthy()
    expect(firstQuoteBody.can_execute).toBeTruthy()
    expect(firstQuoteBody.entry_fee_cents).toBe(28)
    expect(firstQuoteBody.selected_bots).toHaveLength(1)
    expect(firstQuoteBody.selected_bots[0].vault_balance_cents).toBeGreaterThanOrEqual(28)
    expect(firstQuoteBody.selected_bots[0].weekly_budget_remaining_cents).toBeGreaterThanOrEqual(28)
    await expect(page.getByTestId('battle-quote-entry-fee')).toHaveText('$0.28')
    await expect(page.getByTestId('battle-quote-bot')).toHaveCount(1)
    await expect(page.getByTestId('battle-quote-bot').first()).toContainText(/Vault \$/)
    await expect(page.getByTestId('battle-quote-bot').first()).toContainText(/weekly budget left \$/)
    await expect(page.getByRole('button', { name: 'Execute battle' })).toBeEnabled()

    // Add a second case and switch to Underdog and 3-way (2 bots).
    await search.fill(HEATWAVE_CASE)
    const heatwaveOption = page.locator(
      `[data-testid="battle-case-option"][data-case-id="${HEATWAVE_CASE}"]`,
    )
    await expect(heatwaveOption).toBeVisible()
    const secondCaseQuote = waitForPost(
      page,
      '/api/games/battles/quote',
      (body) =>
        Array.isArray(body.case_ids) &&
        (body.case_ids as string[]).length === 2 &&
        (body.case_ids as string[])[1] === HEATWAVE_CASE,
    )
    await heatwaveOption
      .getByRole('button', { name: /^Add to battle/ })
      .click()
    await secondCaseQuote
    await expect(page.getByTestId('battle-sequence-item')).toHaveCount(2)
    await expect(page.getByTestId('battle-fee-total')).toHaveText('$0.56')
    await expect(page.getByTestId('battle-quote-entry-fee')).toHaveText('$0.56')

    const underdogQuote = waitForPost(
      page,
      '/api/games/battles/quote',
      (body) =>
        Array.isArray(body.case_ids) &&
        (body.case_ids as string[]).length === 2 &&
        body.mode === 'underdog' &&
        body.opponents === 1,
    )
    await page.getByRole('button', { name: 'Underdog' }).click()
    await underdogQuote
    await expect(page.getByRole('button', { name: 'Underdog' })).toHaveAttribute('aria-pressed', 'true')
    await expect(page.getByTestId('battle-quote-panel')).toContainText('· Underdog')

    const threeWayQuote = waitForPost(
      page,
      '/api/games/battles/quote',
      (body) =>
        Array.isArray(body.case_ids) &&
        (body.case_ids as string[]).length === 2 &&
        body.mode === 'underdog' &&
        body.opponents === 2,
    )
    await page.getByRole('button', { name: '3-way' }).click()
    const threeWayQuoteResponse = await threeWayQuote
    expect(threeWayQuoteResponse.ok()).toBeTruthy()
    const threeWayQuoteBody = (await threeWayQuoteResponse.json()) as {
      valid: boolean
      can_execute: boolean
      entry_fee_cents: number
      opponents: number
      selected_bots: Array<{
        actor_id: string
        vault_balance_cents: number
        weekly_budget_remaining_cents: number
      }>
    }
    expect(threeWayQuoteBody.valid).toBeTruthy()
    expect(threeWayQuoteBody.can_execute).toBeTruthy()
    expect(threeWayQuoteBody.opponents).toBe(2)
    expect(threeWayQuoteBody.entry_fee_cents).toBe(56)
    expect(threeWayQuoteBody.selected_bots).toHaveLength(2)
    for (const bot of threeWayQuoteBody.selected_bots) {
      expect(bot.vault_balance_cents).toBeGreaterThanOrEqual(threeWayQuoteBody.entry_fee_cents)
      expect(bot.weekly_budget_remaining_cents).toBeGreaterThanOrEqual(
        threeWayQuoteBody.entry_fee_cents,
      )
    }
    await expect(page.getByTestId('battle-quote-bot')).toHaveCount(2)
    await expect(page.getByText('3 seats · seat 0 is you')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Execute battle' })).toBeEnabled()

    const executeBattle = waitForPost(
      page,
      '/api/games/battles',
      (body) =>
        Array.isArray(body.case_ids) &&
        (body.case_ids as string[]).length === 2 &&
        body.mode === 'underdog' &&
        body.opponents === 2,
    )
    await page.getByRole('button', { name: 'Execute battle' }).click()
    const executeBattleResponse = await executeBattle
    expect(executeBattleResponse.ok()).toBeTruthy()
    const battleBody = (await executeBattleResponse.json()) as {
      mode: string
      seats: Array<{ seat_index: number; outcomes: unknown[] }>
      winner_seat: number
    }
    expect(battleBody.mode).toBe('underdog')
    expect(battleBody.seats).toHaveLength(3)
    expect(battleBody.seats.every((seat) => seat.outcomes.length === 2)).toBeTruthy()

    const result = page.getByTestId('battle-result')
    await expect(result).toBeVisible()
    await expect(result).toHaveAttribute('data-mode', 'underdog')
    const reveal = page.getByTestId('battle-seat-reveal')
    await expect(reveal).toBeVisible()
    await expect(reveal).toHaveAttribute('data-mode', 'underdog')
    const skipReveal = page.getByRole('button', { name: 'Skip reveal' })
    if (await skipReveal.isVisible().catch(() => false)) {
      await skipReveal.click()
    }
    await expect(page.getByTestId('battle-winner-summary')).toBeVisible()
    await expect(page.getByTestId('battle-reveal-cell')).toHaveCount(6)
    await expect(page.locator('[data-testid="battle-reveal-cell"][data-revealed="true"]')).toHaveCount(6)
    await expect(page.locator('[data-testid="battle-reveal-round"]')).toHaveCount(2)
    await expect(page.getByTestId('battle-seat-total')).toHaveCount(3)
    await expect(page.getByTestId('battle-winner-summary')).toContainText('Lowest total wins:')
    await expect(page.getByTestId('battle-winner-summary').getByText('Winner', { exact: true })).toHaveCount(1)
    await expect(page.locator('[data-testid="battle-reveal-cell"][data-revealed="true"]').first().getByTestId('game-outcome')).toBeVisible()
    await expect(result.getByText(/Player won|Bot won/).first()).toBeVisible()

    // Replay reveal remounts the staged reveal and eventually shows the same summary.
    await page.getByRole('button', { name: 'Replay reveal' }).click()
    const replaySkip = page.getByRole('button', { name: 'Skip reveal' })
    if (await replaySkip.isVisible().catch(() => false)) {
      await replaySkip.click()
    }
    await expect(page.getByTestId('battle-winner-summary')).toBeVisible()
    await expect(page.locator('[data-testid="battle-reveal-cell"][data-revealed="true"]')).toHaveCount(6)

    // Rematch clears the result and requests a fresh quote for the same table.
    const rematchQuote = waitForPost(
      page,
      '/api/games/battles/quote',
      (body) =>
        Array.isArray(body.case_ids) &&
        (body.case_ids as string[]).length === 2 &&
        body.mode === 'underdog' &&
        body.opponents === 2,
    )
    await page.getByRole('button', { name: 'Rematch' }).click()
    const rematchQuoteResponse = await rematchQuote
    expect(rematchQuoteResponse.ok()).toBeTruthy()
    await expect(result).toBeHidden()
    await expect(page.getByTestId('battle-quote-bot')).toHaveCount(2)
    await expect(page.getByRole('button', { name: 'Execute battle' })).toBeEnabled()
    expect(trader.id).toBeTruthy()
  })

  test('arcade pass progression claims, forfeit copy and progression notification deep link', async ({
    ctx,
  }) => {
    test.setTimeout(180_000)
    const trader = await ctx.createTrader({ vaultCents: 50_000, goto: '' })
    const { page } = ctx
    const openBulk = await page.request.post(`/api/games/cases/${CHEAP_CASE}/open`, {
      data: { qty: 100 },
      headers: { 'X-Idempotency-Key': `e2e-progression-${trader.id}` },
    })
    expect(openBulk.ok()).toBeTruthy()
    const bulkBody = (await openBulk.json()) as { outcomes: unknown[]; qty: number }
    expect(bulkBody.qty).toBe(100)
    expect(bulkBody.outcomes).toHaveLength(100)

    await gotoShell(page, '/games/progression')
    await waitForRouteReady(page)
    await expect(page.getByTestId('games-progression-page')).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Arcade Pass & Progression' })).toBeVisible()
    await expect(page.getByTestId('game-pass-panel')).toBeVisible()
    await expect(page.getByTestId('pass-season-countdown')).toHaveText(/\d+d \d+h|\d{2}:\d{2}/)
    await expect(page.getByTestId('forfeit-warning')).toContainText('will forfeit at season rollover')
    await expect(page.getByTestId('forfeit-warning')).toContainText('1 unlocked tier(s) and 1 completed mission(s)')
    await expect(
      page.getByText(
        /Unlocked tiers and completed missions forfeit at season rollover if left unclaimed/,
      ),
    ).toBeVisible()
    await expect(page.getByTestId('game-achievements-panel')).toBeVisible()
    await expect(page.getByTestId('achievement-item')).toHaveCount(12)
    await expect(page.getByTestId('game-missions-panel')).toBeVisible()
    await expect(page.getByTestId('mission-item')).toHaveCount(5)
    await expect(page.getByTestId('pass-tier-1')).toHaveAttribute('data-state', 'unlocked')
    const completeMission = page.locator('[data-testid="mission-item"][data-state="complete"]')
    await expect(completeMission).toHaveCount(1)

    const claimTier = waitForPost(
      page,
      '/api/games/progression/claim',
      (body) =>
        body.season_index != null &&
        typeof body.target === 'object' &&
        body.target != null &&
        (body.target as { kind?: string }).kind === 'pass_tier' &&
        (body.target as { tier?: number }).tier === 1,
    )
    await page.getByRole('button', { name: 'Claim tier 1' }).click()
    const claimTierResponse = await claimTier
    expect(claimTierResponse.ok()).toBeTruthy()
    const claimTierBody = (await claimTierResponse.json()) as { claimed: boolean; title_id: string | null }
    expect(claimTierBody.claimed).toBeTruthy()
    expect(claimTierBody.title_id).toBeTruthy()
    await expect(page.getByTestId('pass-tier-1')).toHaveAttribute('data-state', 'claimed')
    await expect(page.getByTestId('earned-title-item').first()).toBeVisible()

    const claimMission = waitForPost(
      page,
      '/api/games/progression/claim',
      (body) =>
        typeof body.target === 'object' &&
        body.target != null &&
        (body.target as { kind?: string }).kind === 'mission' &&
        typeof (body.target as { mission_id?: string }).mission_id === 'string',
    )
    await completeMission.getByRole('button', { name: /Claim mission/ }).click()
    const claimMissionResponse = await claimMission
    expect(claimMissionResponse.ok()).toBeTruthy()
    const claimMissionBody = (await claimMissionResponse.json()) as {
      claimed: boolean
      xp_awarded: number
      xp_total: number
    }
    expect(claimMissionBody.claimed).toBeTruthy()
    expect(claimMissionBody.xp_awarded).toBeGreaterThan(0)
    expect(claimMissionBody.xp_total).toBeGreaterThan(100)
    await expect(page.locator('[data-testid="mission-item"][data-state="claimed"]')).toHaveCount(1)
    await expect(page.getByTestId('forfeit-warning')).toContainText('1 unlocked tier(s) and 0 completed mission(s)')

    await gotoShell(page, '/games')
    await page.getByRole('button', { name: /^Notifications/ }).click()
    const notifications = page.getByRole('dialog', { name: 'Notification center' })
    await expect(notifications).toBeVisible()
    const progressionNotification = notifications
      .getByRole('button', { name: /Arcade Pass reward claimed/ })
      .first()
    await expect(progressionNotification).toContainText('Open Arcade Pass')
    await progressionNotification.click()
    await expect(page).toHaveURL(/\/games\/progression$/)
    await expect(page.getByTestId('games-progression-page')).toBeVisible()
  })

  test('leaderboards scope and board tabs, eligibility notes and player/bot rows', async ({ ctx }) => {
    test.setTimeout(120_000)
    const trader = await ctx.createTrader({ vaultCents: 100_000, goto: '' })
    const { page } = ctx
    // Ensure the seeded bots exist and produce a fresh active battle winner
    // (the profile or an active bot) for the season battle-wins board.
    await ctx.testHelper('/ticks', { ticks: 1 })
    const battle = await page.request.post('/api/games/battles', {
      data: { case_ids: [CHEAP_CASE], opponents: 1, mode: 'underdog' },
      headers: { 'X-Idempotency-Key': `e2e-leaderboard-battle-${trader.id}` },
    })
    expect(battle.ok()).toBeTruthy()
    await gotoShell(page, '/games/leaderboards')
    await waitForRouteReady(page)
    await expect(page.getByTestId('games-leaderboards-page')).toBeVisible()
    await expect(page.getByRole('heading', { name: 'Leaderboards' })).toBeVisible()
    await expect(page.getByTestId('leaderboard-season-countdown')).toBeVisible()
    await expect(page.getByTestId('leaderboard-scope-note')).toContainText('Players only')
    await expect(page.getByTestId('game-leaderboard-table')).toBeVisible()
    await expect(page.getByRole('tab', { name: 'Lifetime' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('tab', { name: 'Largest pull' })).toHaveAttribute('aria-selected', 'true')

    const seasonPull = waitForGet(page, '/api/games/leaderboards', (url) => {
      return url.searchParams.get('scope') === 'season' && url.searchParams.get('board') === 'largest_pull'
    })
    await page.getByRole('tab', { name: 'Season', exact: true }).click()
    await seasonPull
    await expect(page.getByRole('tab', { name: 'Season', exact: true })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('leaderboard-scope-note')).toContainText('Players only')

    const seasonBattle = waitForGet(page, '/api/games/leaderboards', (url) => {
      return url.searchParams.get('scope') === 'season' && url.searchParams.get('board') === 'battle_wins'
    })
    await page.getByRole('tab', { name: 'Battle wins' }).click()
    const seasonBattleResponse = await seasonBattle
    expect(seasonBattleResponse.ok()).toBeTruthy()
    const seasonBattleBody = (await seasonBattleResponse.json()) as {
      entries: Array<{ rank: number; actor_kind: string; value: number; value_unit: string }>
    }
    expect(seasonBattleBody.entries.length).toBeGreaterThan(0)
    expect(seasonBattleBody.entries[0].rank).toBe(1)
    expect(seasonBattleBody.entries[0].value).toBeGreaterThan(0)
    expect(seasonBattleBody.entries[0].value_unit).toBe('wins')
    await expect(page.getByTestId('leaderboard-scope-note')).toContainText('Players and active bots')
    await expect(page.getByTestId('leaderboard-row').first()).toBeVisible()
    await expect(page.getByTestId('leaderboard-row').first()).toContainText('wins')

    const underdogBoard = waitForGet(page, '/api/games/leaderboards', (url) => {
      return url.searchParams.get('scope') === 'lifetime' && url.searchParams.get('board') === 'underdog_wins'
    })
    await page.getByRole('tab', { name: 'Lifetime' }).click()
    await page.getByRole('tab', { name: 'Underdog wins' }).click()
    await underdogBoard
    await expect(page.getByRole('tab', { name: 'Underdog wins' })).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('leaderboard-scope-note')).toContainText('Players and active bots')

    const seasonXp = waitForGet(page, '/api/games/leaderboards', (url) => {
      return url.searchParams.get('scope') === 'season' && url.searchParams.get('board') === 'season_xp'
    })
    await page.getByRole('tab', { name: 'Season', exact: true }).click()
    await page.getByRole('tab', { name: 'Season XP' }).click()
    await seasonXp
    await expect(page.getByTestId('leaderboard-scope-note')).toContainText('Players only')
  })

  test('all games routes pass automated axe checks without critical/serious violations', async ({
    ctx,
  }) => {
    test.setTimeout(300_000)
    await ctx.createTrader({
      vaultCents: 50_000,
      items: [{ sku: BANANA_STACK, quantity: 2 }],
      goto: '',
    })
    const { page } = ctx
    await page.emulateMedia({ reducedMotion: 'reduce' })

    const routes: Array<{ path: string; ready: () => Promise<void> }> = [
      {
        path: '/games',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Games Arcade' })).toBeVisible()
          await expect(page.getByTestId('case-of-day')).toBeVisible()
        },
      },
      {
        path: '/games/cases',
        ready: async () => {
          await expect(page.getByText('Showing 100 of 100 cases')).toBeVisible()
          await expect(page.getByTestId('game-case-card').first()).toBeVisible()
        },
      },
      {
        path: `/games/cases/${CHEAP_CASE}`,
        ready: async () => {
          await expect(page.getByRole('heading', { name: CHEAP_CASE_NAME })).toBeVisible()
          await expect(page.getByTestId('game-ev-calculator')).toBeVisible()
        },
      },
      {
        path: '/games/upgrader',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Upgrader', exact: true })).toBeVisible()
          await expect(page.getByTestId('upgrader-target-row').first()).toBeVisible()
        },
      },
      {
        path: '/games/battles',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Case Battles' })).toBeVisible()
          await expect(page.getByTestId('battle-case-option').first()).toBeVisible()
        },
      },
      {
        path: '/games/history',
        ready: async () => {
          await expect(page.getByRole('heading', { name: /Game history & feed/ })).toBeVisible()
          await expect(page.getByTestId('game-stats-panel')).toBeVisible()
        },
      },
      {
        path: '/games/progression',
        ready: async () => {
          await expect(page.getByTestId('games-progression-page')).toBeVisible()
          await expect(page.getByTestId('pass-tier-1')).toBeVisible()
        },
      },
      {
        path: '/games/leaderboards',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Leaderboards' })).toBeVisible()
          await expect(page.getByTestId('leaderboard-scope-note')).toBeVisible()
        },
      },
    ]

    const serious: string[] = []
    const critical: string[] = []
    for (const route of routes) {
      await gotoShell(page, route.path)
      await waitForRouteReady(page)
      await route.ready()
      await waitForRouteReady(page)
      const results = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
        .analyze()
      for (const violation of results.violations) {
        const entry = `${route.path} · ${violation.id} (${violation.impact}) ×${violation.nodes.length}: ${violation.nodes
          .slice(0, 2)
          .map((node) => node.target.join(' '))
          .join(' | ')}`
        if (violation.impact === 'critical') {
          critical.push(entry)
        } else if (violation.impact === 'serious') {
          serious.push(entry)
        }
      }
    }
    if (critical.length > 0 || serious.length > 0) {
      console.log('AXE_GAMES_FINDINGS\n' + [...critical, ...serious].join('\n'))
    }
    expect(critical, `Critical axe violations:\n${critical.join('\n')}`).toEqual([])
    expect(serious, `Serious axe violations:\n${serious.join('\n')}`).toEqual([])
  })

  test('all games routes have no horizontal overflow at 360, 768 and 1440px', async ({ ctx }) => {
    test.setTimeout(300_000)
    await ctx.createTrader({
      vaultCents: 50_000,
      items: [{ sku: BANANA_STACK, quantity: 2 }],
      goto: '',
    })
    const { page } = ctx
    await page.emulateMedia({ reducedMotion: 'reduce' })

    const routes: Array<{ path: string; ready: () => Promise<void> }> = [
      {
        path: '/games',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Games Arcade' })).toBeVisible()
        },
      },
      {
        path: '/games/cases',
        ready: async () => {
          await expect(page.getByText('Showing 100 of 100 cases')).toBeVisible()
        },
      },
      {
        path: `/games/cases/${CHEAP_CASE}`,
        ready: async () => {
          await expect(page.getByRole('heading', { name: CHEAP_CASE_NAME })).toBeVisible()
        },
      },
      {
        path: '/games/upgrader',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Upgrader', exact: true })).toBeVisible()
          await expect(page.getByTestId('upgrader-target-row').first()).toBeVisible()
        },
      },
      {
        path: '/games/battles',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Case Battles' })).toBeVisible()
          await expect(page.getByTestId('battle-case-option').first()).toBeVisible()
        },
      },
      {
        path: '/games/history',
        ready: async () => {
          await expect(page.getByRole('heading', { name: /Game history & feed/ })).toBeVisible()
          await expect(page.getByTestId('game-stats-panel')).toBeVisible()
        },
      },
      {
        path: '/games/progression',
        ready: async () => {
          await expect(page.getByTestId('games-progression-page')).toBeVisible()
          await expect(page.getByTestId('pass-tier-1')).toBeVisible()
        },
      },
      {
        path: '/games/leaderboards',
        ready: async () => {
          await expect(page.getByRole('heading', { name: 'Leaderboards' })).toBeVisible()
          await expect(page.getByTestId('game-leaderboard-table')).toBeVisible()
        },
      },
    ]

    for (const width of [360, 768, 1440]) {
      await page.setViewportSize({ width, height: width === 360 ? 800 : 900 })
      for (const route of routes) {
        await gotoShell(page, route.path)
        await waitForRouteReady(page)
        await route.ready()
        await expectNoHorizontalOverflow(page, `${route.path} @ ${width}px`)
      }
    }
  })
})
