import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { UpgradePreviewResult } from '../../api/games'
import {
  envelope,
  errorResponse,
  jsonResponse,
  makeInventoryItem,
  makeOutcome,
  makePreferences,
  makeUpgradePreviewResult,
  makeUpgradeResult,
  makeUpgraderTarget,
} from '../../test/gamesFixtures'
import {
  renderUpgrader,
  selectStake,
  selectTarget,
  type ExecuteHandler,
} from './GamesUpgraderPage.testSupport'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('GamesUpgraderPage', () => {
  it('executeUsesIdempotencyKeyRetrySameKeyThenNewUpgradeSameTargetClearsInputs', async () => {
    const user = userEvent.setup()
    const executeHandlers: ExecuteHandler[] = [
      () => Promise.reject(new TypeError('Failed to fetch')),
      () => jsonResponse(envelope(makeUpgradeResult())),
      () =>
        jsonResponse(
          envelope(
            makeUpgradeResult({
              record_id: 'game_000011',
              serial: 11,
              delivered: makeOutcome({
                item_id: 'inst_newer',
                sku: 'skin-awp-dragon-lore_fn_normal',
                estimated_value_cents: 21_000,
              }),
            }),
          ),
        ),
    ]
    const made = renderUpgrader({ executeHandlers })
    await selectStake(user)
    await selectTarget(user)
    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(executeButton).toBeEnabled())

    await user.click(executeButton)
    expect(
      await screen.findByText(/Cannot reach the VAULT730 server/i),
    ).toBeInTheDocument()
    expect(made.executeCalls).toHaveLength(1)
    expect(made.executeCalls[0].key).toBeTruthy()
    expect(made.executeCalls[0].body).toMatchObject({
      instance_ids: ['inst_1'],
      stacks: [],
      target_sku: 'skin-awp-dragon-lore_fn_normal',
    })

    const retry = await screen.findByRole('button', { name: /Retry/i })
    await user.click(retry)
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).toBe(made.executeCalls[0].key)

    const result = await screen.findByTestId('upgrader-result')
    expect(result).toHaveTextContent(/won/i)
    expect(within(result).getByRole('button', { name: 'Keep' })).toBeInTheDocument()
    expect(within(result).getByRole('button', { name: /Sell to VAULT/i })).toBeInTheDocument()
    expect(within(result).getByRole('button', { name: /List on Market/i })).toBeInTheDocument()
    expect(within(result).getByRole('link', { name: /game history/i })).toHaveAttribute(
      'href',
      '/games/history',
    )

    await user.click(within(result).getByRole('button', { name: 'Replay' }))
    const replayPanel = await screen.findByTestId('game-replay-panel')
    expect(replayPanel).toHaveTextContent('game_000010')
    expect(replayPanel).toHaveTextContent('AWP | Dragon Lore')
    expect(made.executeCalls).toHaveLength(2)
    await user.click(screen.getByRole('button', { name: 'Close dialog' }))

    const newUpgrade = screen.getByRole('button', { name: /New upgrade with same target/i })
    await user.click(newUpgrade)
    expect(screen.queryByTestId('upgrader-result')).not.toBeInTheDocument()
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent(/No stake selected/i)
    expect(screen.getByRole('button', { name: /Use target: AWP \| Dragon Lore/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    const checkbox = screen.getByRole('checkbox', { name: /\(instance #1\)/i })
    expect(checkbox).not.toBeChecked()
    await user.click(checkbox)
    const nextExecute = screen.getByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(nextExecute).toBeEnabled())
    await user.click(nextExecute)
    await waitFor(() => expect(made.executeCalls).toHaveLength(3))
    expect(made.executeCalls[2].key).toBeTruthy()
    expect(made.executeCalls[2].key).not.toBe(made.executeCalls[0].key)
    expect(made.executeCalls[2].body).toMatchObject({
      instance_ids: ['inst_1'],
      target_sku: 'skin-awp-dragon-lore_fn_normal',
    })
  })

  it('upgraderValidationErrorsAndDisabledStates', async () => {
    const user = userEvent.setup()
    const invalidPreview: UpgradePreviewResult = {
      valid: false,
      errors: [
        { code: 'upgrade_item_unavailable', message: 'Stake item is locked' },
        { code: 'upgrade_target_too_cheap', message: 'Target value must exceed stake' },
        { code: 'upgrade_chance_too_low', message: 'Raw chance is below the 1% floor' },
        { code: 'upgrade_target_invalid', message: 'Target has no usable price' },
      ],
      preview: null,
    }
    const first = makeUpgraderTarget({ name: 'First Target' })
    const second = makeUpgraderTarget({
      sku: 'skin-second_target_fn_normal',
      name: 'Second Target',
      expected_value_cents: 25_000,
    })
    const made = renderUpgrader({
      targetItems: [first, second],
      previewHandlers: [
        () => jsonResponse(envelope(invalidPreview)),
        () => jsonResponse(envelope(makeUpgradePreviewResult())),
      ],
    })

    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    expect(executeButton).toBeDisabled()
    expect(screen.getByTestId('upgrader-preview-panel')).toHaveTextContent(/Select stake items/i)

    await selectStake(user)
    expect(executeButton).toBeDisabled()
    await selectTarget(user, /Use target: First Target/i)

    const panel = screen.getByTestId('upgrader-preview-panel')
    await waitFor(() => {
      expect(within(panel).getAllByTestId('upgrader-preview-error')).toHaveLength(4)
    })
    expect(within(panel).getByText('upgrade_item_unavailable')).toBeInTheDocument()
    expect(within(panel).getByText('Stake item is locked')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_target_too_cheap')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_chance_too_low')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_target_invalid')).toBeInTheDocument()
    const errorList = within(panel).getByTestId('upgrader-preview-errors')
    expect(within(errorList).getByText(/1% floor/i)).toBeInTheDocument()
    expect(within(errorList).getByText(/usable price/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeDisabled()
    expect(made.previewCalls.length).toBeGreaterThan(0)
    expect(made.executeCalls).toHaveLength(0)

    await selectTarget(user, /Use target: Second Target/i)
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeEnabled()
    })
    expect(screen.getByTestId('upgrader-preview-panel')).not.toHaveTextContent(
      'upgrade_item_unavailable',
    )
  })

  it('favoritesTargetTogglePersistsViaPreferences', async () => {
    const user = userEvent.setup()
    const target = makeUpgraderTarget({ sku: 'skin-favorite_fn_normal', name: 'Favorite Target' })
    const made = renderUpgrader({
      preferences: makePreferences({ favorite_target_skus: [] }),
      targetItems: [target],
    })

    const row = await screen.findByTestId('upgrader-target-row')
    const addButton = within(row).getByRole('button', {
      name: /Add Favorite Target to favorites/i,
    })
    await waitFor(() => expect(addButton).toBeEnabled())
    await user.click(addButton)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(1))
    expect(made.preferencePatches[0].key).toBeTruthy()
    expect(made.preferencePatches[0].body).toEqual({
      favorite_target_skus: ['skin-favorite_fn_normal'],
    })

    await waitFor(() => {
      expect(screen.getByTestId('upgrader-pinned-favorites')).toHaveTextContent('Favorite Target')
    })
    const removeButton = await within(
      screen.getByTestId('upgrader-pinned-favorites'),
    ).findByRole('button', { name: /Remove Favorite Target from favorites/i })
    await waitFor(() => expect(removeButton).toBeEnabled())
    await user.click(removeButton)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(2))
    expect(made.preferencePatches[1].key).toBeTruthy()
    expect(made.preferencePatches[1].key).not.toBe(made.preferencePatches[0].key)
    expect(made.preferencePatches[1].body).toEqual({ favorite_target_skus: [] })
    await waitFor(() => {
      expect(screen.queryByTestId('upgrader-pinned-favorites')).not.toBeInTheDocument()
    })
  })

  it('ladderStepKeepsTargetNameWhilePreviewLoadsAndWhenPreviewIsInvalid', async () => {
    const user = userEvent.setup()
    const loadingTarget = makeUpgraderTarget({
      sku: 'skin-loading_target_fn_normal',
      name: 'Loading Target',
    })
    const invalidTarget = makeUpgraderTarget({
      sku: 'skin-invalid_target_fn_normal',
      name: 'Invalid Target',
      expected_value_cents: 500,
    })
    const made = renderUpgrader({
      targetItems: [loadingTarget, invalidTarget],
      previewHandlers: [
        () => new Promise<Response>(() => {}),
        () =>
          jsonResponse(
            envelope({
              valid: false,
              errors: [
                {
                  code: 'upgrade_target_too_cheap',
                  message: 'Target value must exceed stake',
                },
              ],
              preview: null,
            }),
          ),
      ],
    })
    await selectStake(user)
    await selectTarget(user, /Use target: Loading Target/i)
    await waitFor(() => expect(made.previewCalls).toHaveLength(1))
    const loadingStep = screen.getByTestId('upgrader-ladder-step')
    expect(loadingStep).toHaveTextContent('Loading Target')
    expect(loadingStep).not.toHaveTextContent('skin-loading_target_fn_normal')
    expect(loadingStep).toHaveTextContent(/No valid preview yet/i)

    await selectTarget(user, /Use target: Invalid Target/i)
    const panel = screen.getByTestId('upgrader-preview-panel')
    await waitFor(() => {
      expect(within(panel).getByText('upgrade_target_too_cheap')).toBeInTheDocument()
    })
    const invalidStep = screen.getByTestId('upgrader-ladder-step')
    expect(invalidStep).toHaveTextContent('Invalid Target')
    expect(invalidStep).not.toHaveTextContent('skin-invalid_target_fn_normal')
    expect(invalidStep).toHaveTextContent(/No valid preview yet/i)
    expect(within(panel).getByText('Target value must exceed stake')).toBeInTheDocument()
  })

  it('preservesSelectionAfterValidationErrorAndUsesFreshKeyOnRetry', async () => {
    const user = userEvent.setup()
    const made = renderUpgrader({
      executeHandlers: [
        () => errorResponse('upgrade_item_unavailable', 'Item became unavailable', 400),
        () => jsonResponse(envelope(makeUpgradeResult())),
      ],
    })
    await selectStake(user)
    await selectTarget(user)
    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)

    expect(await screen.findByText('Item became unavailable')).toBeInTheDocument()
    expect(made.executeCalls).toHaveLength(1)
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent('AK-47 | Redline')
    expect(screen.getByRole('checkbox', { name: /\(instance #1\)$/i })).toBeChecked()

    await user.click(screen.getByRole('button', { name: /Execute upgrade/i }))
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).not.toBe(made.executeCalls[0].key)
    expect(await screen.findByTestId('upgrader-result')).toBeInTheDocument()
  })

  it('shows the server opt-in auto-sell summary for a won upgrader result', async () => {
    const user = userEvent.setup()
    renderUpgrader({
      preferences: { auto_sell_threshold_cents: 50_000, instant_resolve: true },
      executeHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeUpgradeResult({
                auto_sell: {
                  threshold_cents: 50_000,
                  sold_groups: [
                    {
                      sku: 'skin-awp-dragon-lore_fn_normal',
                      display_name: 'AWP | Dragon Lore',
                      qty: 1,
                      proceeds_cents: 15_000,
                    },
                  ],
                  skipped_groups: [],
                  total_proceeds_cents: 15_000,
                  wallet_vault_after_cents: 115_000,
                },
              }),
            ),
          ),
      ],
    })
    await selectStake(user)
    await selectTarget(user)
    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)
    const result = await screen.findByTestId('upgrader-result')
    const summary = await within(result).findByTestId('game-auto-sell-summary')
    expect(summary).toHaveTextContent('AWP | Dragon Lore ×1')
    expect(summary).toHaveTextContent('$150.00')
    expect(summary).toHaveTextContent(/Vault balance after \$1,150\.00/)
    expect(within(result).getByTestId('game-result-actions-empty')).toHaveTextContent(
      /auto-sold to VAULT/i,
    )
    expect(within(result).queryByRole('button', { name: /Sell/ })).not.toBeInTheDocument()
  })

  it('shows empty state when only locked or promo inventory exists and handles missing session preferences', async () => {
    const locked = makeInventoryItem({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      locked: true,
      status: 'locked',
      promo_purchase: false,
    })
    const promo = makeInventoryItem({
      id: 'inst_promo',
      instance_id: 'inst_promo',
      promo_purchase: true,
    })
    renderUpgrader({ inventory: [locked, promo], preferences: null })
    expect(await screen.findAllByTestId('upgrader-inventory-item')).toHaveLength(2)
    expect(screen.getByTestId('upgrader-item-empty-state')).toHaveTextContent(
      /No eligible stake items/i,
    )
    expect(screen.getByTestId('upgrader-item-empty-state')).toHaveTextContent(/locked/i)
    expect(screen.getByTestId('upgrader-item-empty-state')).toHaveTextContent(/promo/i)
  })
})
