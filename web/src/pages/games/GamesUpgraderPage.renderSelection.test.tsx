import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  envelope,
  jsonResponse,
  makeInventoryItem,
  makeStackInventoryItem,
  makeUpgradePreview,
  makeUpgradePreviewResult,
  makeUpgradeResult,
  makeUpgradeStepPreview,
  makeUpgraderTarget,
} from '../../test/gamesFixtures'
import {
  renderUpgrader,
  selectStake,
  selectTarget,
  type PreviewHandler,
} from './GamesUpgraderPage.testSupport'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('GamesUpgraderPage', () => {
  it('appliesScopedGamesThemeAndRendersChanceGaugeAndLostResultState', async () => {
    const user = userEvent.setup()
    const made = renderUpgrader({
      executeHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeUpgradeResult({
                won: false,
                delivered: null,
                delivered_expected_value_cents: null,
                delivered_actual_intrinsic_value_cents: null,
                message: 'Upgrade lost: target roll missed',
              }),
            ),
          ),
      ],
    })

    expect(made.view.container.querySelector('.games-theme')).not.toBeNull()
    expect(await screen.findByTestId('upgrader-item-picker')).toHaveClass(
      'games-panel',
      'games-item-picker',
    )
    expect(screen.getByTestId('upgrader-target-picker')).toHaveClass('games-panel')

    await selectStake(user)
    await selectTarget(user)
    const panel = await screen.findByTestId('upgrader-preview-panel')
    await waitFor(() =>
      expect(within(panel).getByTestId('upgrader-chance-dial')).toHaveAttribute(
        'data-chance-bps',
        '4750',
      ),
    )
    expect(panel).toHaveClass('games-panel', 'games-preview-console')
    const dial = within(panel).getByTestId('upgrader-chance-dial')
    expect(dial).toHaveAttribute('data-chance-percent', '47.5')
    expect(within(panel).getByTestId('upgrader-preview-chance')).toHaveTextContent('47.50%')
    const gauge = within(panel).getByTestId('upgrader-chance-gauge')
    expect(gauge).toHaveClass('games-gauge')
    expect(gauge).toHaveAttribute('role', 'progressbar')
    expect(gauge).toHaveAttribute('aria-valuenow', '47.5')
    expect(within(panel).getByTestId('upgrader-chance-arc')).toHaveClass('games-chance-fill')

    const execute = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(execute).toBeEnabled())
    expect(execute).toHaveClass('games-cta')
    await user.click(execute)

    const result = await screen.findByTestId('upgrader-result')
    expect(result).toHaveAttribute('data-won', 'false')
    expect(result).toHaveClass('games-result-panel')
    expect(result.closest('.games-theme')).not.toBeNull()
    expect(within(result).getByText('Upgrade lost')).toBeInTheDocument()
    expect(result.querySelector('.games-result-empty')).not.toBeNull()
    expect(within(result).queryByTestId('game-outcome-grid')).not.toBeInTheDocument()
    expect(within(result).getByRole('button', { name: 'Replay' })).toHaveClass(
      'games-secondary',
    )
  })

  it('stylesWonUpgraderResultAndSkipsEntranceAnimationUnderReducedMotion', async () => {
    const user = userEvent.setup()
    const originalMatchMedia = window.matchMedia
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: vi.fn((query: string) => ({
        matches: query.includes('reduce'),
        media: query,
        onchange: null,
        addListener: vi.fn(),
        removeListener: vi.fn(),
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    })
    try {
      const made = renderUpgrader()
      expect(made.view.container.querySelector('.games-theme')).not.toBeNull()
      await selectStake(user)
      await selectTarget(user)
      const execute = await screen.findByRole('button', { name: /Execute upgrade/i })
      await waitFor(() => expect(execute).toBeEnabled())
      await user.click(execute)
      const result = await screen.findByTestId('upgrader-result')
      expect(result).toHaveAttribute('data-won', 'true')
      expect(result).toHaveClass('games-result-panel')
      expect(result).not.toHaveClass('animate-fade-in')
      expect(result.querySelector('.games-result-outcome')).not.toBeNull()
      expect(within(result).getByTestId('game-outcome-grid')).toBeInTheDocument()
      expect(within(result).getByTestId('game-result-actions')).toHaveClass(
        'games-result-actions',
      )
    } finally {
      Object.defineProperty(window, 'matchMedia', {
        writable: true,
        configurable: true,
        value: originalMatchMedia,
      })
    }
  })

  it('upgraderItemPickerDisablesLockedPromoAndCapsAt20', async () => {
    const user = userEvent.setup()
    const eligible = Array.from({ length: 21 }, (_, index) =>
      makeInventoryItem({
        id: `inst_${index + 1}`,
        instance_id: `inst_${index + 1}`,
        name: `Eligible Skin ${index + 1}`,
        sku: `skin-eligible-${index + 1}_ft_normal`,
        unit_value_cents: 1_000,
        value_cents: 1_000,
      }),
    )
    const locked = makeInventoryItem({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      name: 'Locked Skin',
      locked: true,
      status: 'locked',
      lock_kind: 'trade',
    })
    const promo = makeInventoryItem({
      id: 'inst_promo',
      instance_id: 'inst_promo',
      name: 'Promo Skin',
      promo_purchase: true,
    })
    const escrowed = makeInventoryItem({
      id: 'inst_listed',
      instance_id: 'inst_listed',
      name: 'Listed Skin',
      status: 'listed',
      escrow_order_id: 'ord_1',
    })
    const collateral = makeInventoryItem({
      id: 'inst_collateral',
      instance_id: 'inst_collateral',
      name: 'Collateral Skin',
      lock_kind: 'collateral',
    })
    const promoStack = makeStackInventoryItem({
      id: 'stk_promo',
      stack_id: 'stk_promo',
      promo_purchase: true,
      qty: 4,
    })
    renderUpgrader({
      inventory: [...eligible, locked, promo, escrowed, collateral, promoStack],
    })

    const lockedRow = (
      await screen.findAllByTestId('upgrader-inventory-item')
    ).find((node) => node.getAttribute('data-item-id') === 'inst_locked')!
    expect(within(lockedRow).getByRole('checkbox')).toBeDisabled()
    expect(lockedRow).toHaveTextContent(/Locked/i)

    const promoRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_promo')!
    expect(within(promoRow).getByRole('checkbox')).toBeDisabled()
    expect(promoRow).toHaveTextContent(/Promo purchase/i)

    const escrowRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_listed')!
    expect(within(escrowRow).getByRole('checkbox')).toBeDisabled()
    expect(escrowRow).toHaveTextContent(/Escrow/i)

    const collateralRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_collateral')!
    expect(within(collateralRow).getByRole('checkbox')).toBeDisabled()
    expect(collateralRow).toHaveTextContent(/collateral/i)

    const promoStackRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'stk_promo')!
    expect(within(promoStackRow).getByRole('spinbutton')).toBeDisabled()
    expect(promoStackRow).toHaveTextContent(/Promo purchase/i)

    for (const item of eligible.slice(0, 20)) {
      const checkbox = screen.getByRole('checkbox', {
        name: new RegExp(`\\(instance #${item.id.replace(/^inst_/, '')}\\)$`),
      })
      expect(checkbox).toBeEnabled()
      await user.click(checkbox)
    }
    expect(screen.getByTestId('upgrader-stake-units')).toHaveTextContent('20 / 20 units')
    const lastCheckbox = screen.getByRole('checkbox', { name: /\(instance #21\)$/ })
    expect(lastCheckbox).toBeDisabled()
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent('20 selected units')
  })

  it('presetsRequestServerSuggestionsButDisplayPreviewChanceAndFlags', async () => {
    const user = userEvent.setup()
    const target = makeUpgraderTarget({
      advisory_chance_bps: 6_200,
      expected_value_cents: 20_000,
      favorite: false,
    })
    const made = renderUpgrader({
      targetItems: [target],
      previewHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeUpgradePreviewResult({
                preview: makeUpgradePreview({
                  stake_value_cents: 10_000,
                  steps: [
                    makeUpgradeStepPreview({
                      raw_chance_bps: 4_750,
                      chance_bps: 4_750,
                      capped: false,
                      expected_prize_value_cents: 9_500,
                    }),
                  ],
                  cumulative_success_bps: 4_750,
                  cumulative_expected_prize_value_cents: 9_500,
                }),
              }),
            ),
          ),
      ],
    })

    await selectStake(user)
    const presetButton = screen.getByRole('button', { name: '×2' })
    await waitFor(() => expect(presetButton).toBeEnabled())
    await user.click(presetButton)

    await waitFor(() => {
      expect(
        made.targetsCalls.some(
          (call) =>
            call.body.preset === 'x2' &&
            call.body.stake_value_cents === 10_000 &&
            call.key === null,
        ),
      ).toBe(true)
    })
    const presetCall = made.targetsCalls.find((call) => call.body.preset === 'x2')!
    expect(Object.keys(presetCall.body)).toEqual(
      expect.arrayContaining(['preset', 'stake_value_cents', 'limit']),
    )
    expect(presetCall.body).not.toHaveProperty('favorites_only')

    const row = await screen.findByTestId('upgrader-target-row')
    expect(row).toHaveTextContent('$200.00')
    expect(within(row).getByTestId('upgrader-target-advisory-chance')).toHaveTextContent('62.00%')

    await selectTarget(user)
    await waitFor(() => expect(made.previewCalls.length).toBeGreaterThan(0))
    const previewBody = made.previewCalls[made.previewCalls.length - 1].body
    expect(previewBody).toMatchObject({
      instance_ids: ['inst_1'],
      stacks: [],
      target_sku: target.sku,
    })
    expect(previewBody).not.toHaveProperty('stop_on_win')

    const panel = await screen.findByTestId('upgrader-preview-panel')
    await waitFor(() => expect(panel).toHaveTextContent('47.50%'))
    expect(within(panel).getByTestId('upgrader-preview-raw-chance')).toHaveTextContent('47.50%')
    expect(within(panel).getByTestId('upgrader-preview-chance')).toHaveTextContent('47.50%')
    expect(panel).not.toHaveTextContent('62.00%')
    expect(within(panel).getByTestId('upgrader-preview-target')).toHaveTextContent('$200.00')
    expect(within(panel).getByTestId('upgrader-preview-stake')).toHaveTextContent('$100.00')
    expect(panel).toHaveTextContent(/5% house edge/i)
    expect(panel).toHaveTextContent(/1% floor/i)
    expect(panel).toHaveTextContent(/80% cap/i)
    expect(panel).toHaveTextContent(/intrinsic/i)
    expect(within(panel).getByRole('progressbar')).toHaveAttribute('aria-valuenow', '47.5')
    expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeEnabled()
  })

  it('ladderBuilderAllOrNothingCopyAndCumulativePreview', async () => {
    const user = userEvent.setup()
    const first = makeUpgraderTarget({
      sku: 'skin-first_target_fn_normal',
      name: 'First Target',
      expected_value_cents: 20_000,
    })
    const second = makeUpgraderTarget({
      sku: 'skin-second_target_fn_normal',
      name: 'Second Target',
      expected_value_cents: 40_000,
    })
    const previewHandler: PreviewHandler = (body) => {
      if (!body.steps) {
        const requestedSku = body.target_sku
        const match = [first, second].find((target) => target.sku === requestedSku)
        return jsonResponse(
          envelope(
            makeUpgradePreviewResult({
              preview: makeUpgradePreview({
                stake_value_cents: 10_000,
                steps: [
                  makeUpgradeStepPreview({
                    step: 1,
                    target_sku: requestedSku ?? first.sku,
                    target_name: match?.name ?? first.name,
                    target_expected_value_cents:
                      match?.expected_value_cents ?? first.expected_value_cents,
                    raw_chance_bps: 4_750,
                    chance_bps: 4_750,
                    expected_prize_value_cents: 9_500,
                  }),
                ],
                cumulative_success_bps: 4_750,
                cumulative_expected_prize_value_cents: 9_500,
              }),
            }),
          ),
        )
      }
      return jsonResponse(
        envelope(
          makeUpgradePreviewResult({
            preview: makeUpgradePreview({
              stake_value_cents: 10_000,
              steps: [
                makeUpgradeStepPreview({
                  step: 1,
                  target_sku: first.sku,
                  target_name: first.name,
                  target_expected_value_cents: 20_000,
                  raw_chance_bps: 4_750,
                  chance_bps: 4_750,
                  expected_prize_value_cents: 9_500,
                }),
                makeUpgradeStepPreview({
                  step: 2,
                  target_sku: second.sku,
                  target_name: second.name,
                  target_expected_value_cents: 40_000,
                  stake_value_cents: 20_000,
                  raw_chance_bps: 4_750,
                  chance_bps: 4_750,
                  expected_prize_value_cents: 19_000,
                }),
              ],
              cumulative_success_bps: 2_256,
              cumulative_expected_prize_value_cents: 12_345,
            }),
          }),
        ),
      )
    }
    const made = renderUpgrader({
      targetItems: [first, second],
      previewHandlers: [previewHandler, previewHandler, previewHandler],
    })

    await selectStake(user)
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(
      /All steps must win in order/i,
    )
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(
      /Only the final target pays/i,
    )
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(/loss ends the plan/i)
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(/no stop or cash-out/i)
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(/1-step plan stops on/i)

    await selectTarget(user, /Use target: First Target/i)
    await waitFor(() => expect(made.previewCalls.length).toBeGreaterThan(0))
    expect(made.previewCalls[0].body).toMatchObject({
      instance_ids: ['inst_1'],
      target_sku: first.sku,
    })

    await user.click(screen.getByRole('button', { name: 'Add step' }))
    const steps = await screen.findAllByTestId('upgrader-ladder-step')
    expect(steps).toHaveLength(2)
    expect(steps[0]).toHaveAttribute('data-step-index', '0')
    expect(steps[1]).toHaveAttribute('data-step-index', '1')

    await user.click(screen.getByRole('button', { name: /Select step 2/i }))
    await selectTarget(user, /Use target: Second Target/i)

    await waitFor(() => {
      expect(
        made.previewCalls.some(
          (call) =>
            Array.isArray(call.body.steps) &&
            call.body.steps.length === 2 &&
            call.body.steps[0].target_sku === first.sku &&
            call.body.steps[1].target_sku === second.sku,
        ),
      ).toBe(true)
    })
    const ladderPreview = made.previewCalls.find((call) => Array.isArray(call.body.steps))
    expect(ladderPreview?.body).not.toHaveProperty('target_sku')
    expect(ladderPreview?.body).not.toHaveProperty('stop_on_win')

    const previewPanel = await screen.findByTestId('upgrader-preview-panel')
    await waitFor(() => {
      expect(within(previewPanel).getByTestId('upgrader-preview-cumulative-chance')).toHaveTextContent(
        '22.56%',
      )
    })
    expect(within(previewPanel).getByTestId('upgrader-preview-cumulative-ev')).toHaveTextContent(
      '$123.45',
    )
    const previewSteps = within(previewPanel).getAllByTestId('upgrader-preview-step')
    expect(previewSteps).toHaveLength(2)
    expect(previewSteps[0]).toHaveTextContent('First Target')
    expect(previewSteps[0]).toHaveTextContent('47.50%')
    expect(previewSteps[0]).toHaveTextContent('$95.00')
    expect(previewSteps[1]).toHaveTextContent('Second Target')
    expect(previewSteps[1]).toHaveTextContent('$190.00')

    await user.click(screen.getByRole('button', { name: /Remove step 1/i }))
    const remaining = screen.getAllByTestId('upgrader-ladder-step')
    expect(remaining).toHaveLength(1)
    expect(remaining[0]).toHaveTextContent('Second Target')

    await waitFor(() => {
      const last = made.previewCalls[made.previewCalls.length - 1]
      expect(last.body.target_sku).toBe(second.sku)
      expect(last.body).not.toHaveProperty('steps')
    })
    expect(screen.getByRole('button', { name: 'Add step' })).toBeEnabled()
  })
})
