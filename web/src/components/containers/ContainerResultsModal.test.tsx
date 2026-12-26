import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { ContainerOpenResultResponse, ContainerOutcome } from '../../api/types'
import { ContainerResultsModal, type OutcomeLookupEntry } from './ContainerResultsModal'

const NOW = 1_766_210_000_000
const UNLOCK = NOW + 42 * 60_000

function result(overrides: Partial<ContainerOpenResultResponse> = {}): ContainerOpenResultResponse {
  return {
    revision: 5,
    world_time_ms: NOW,
    sku: 'crate-4669_stack',
    opened_qty: 1,
    consumed_containers: 1,
    consumed_keys: 0,
    key_sku: null,
    results: [
      {
        sku: 'skin-ak-redline_ft_normal',
        base_id: 'skin-ak-redline',
        display_name: 'AK-47 | Redline',
        image: 'skin-ak.png',
        rarity: 'rarity_mythical_weapon',
        group: 'rifle',
        is_rare_special: false,
        instance_id: 'inst_out',
        stack_id: null,
        float_micro: 123_456,
        wear: 'ft',
        edition: 'normal',
        pattern_seed: 7,
        pattern_label: null,
        stat_trak: false,
        estimated_value_cents: 1_200,
        cost_basis_cents: 100,
        big_pull: false,
      },
    ],
    total_estimated_value_cents: 1_200,
    best_value_cents: 1_200,
    big_pulls: 0,
    lock_until_ms: UNLOCK,
    lock_scope: 'market',
    message: 'Opened 1 container(s)',
    ...overrides,
  }
}

function renderModal(options: {
  outcomesLocked?: boolean
  lockScope?: string | null
  onSellSelected?: (outcomes: ContainerOutcome[]) => void
  onListSelected?: (outcomes: ContainerOutcome[]) => void
  resultOverrides?: Partial<ContainerOpenResultResponse>
} = {}) {
  const lookup = new Map<string, OutcomeLookupEntry>([
    ['skin-ak-redline_ft_normal', { name: 'AK-47 | Redline', image: 'skin-ak.png' }],
  ])
  return render(
    <ContainerResultsModal
      open
      result={result({ lock_scope: options.lockScope ?? 'market', ...options.resultOverrides })}
      bigPullThresholdCents={5_000}
      outcomesLocked={options.outcomesLocked ?? true}
      lockScope={options.lockScope ?? 'market'}
      lookup={lookup}
      onClose={vi.fn()}
      onSellSelected={options.onSellSelected ?? vi.fn()}
      onMoveSelected={vi.fn()}
      onListSelected={options.onListSelected ?? vi.fn()}
      onOpenAgain={vi.fn()}
      openAgainDisabledReason="No containers left."
    />,
  )
}

describe('ContainerResultsModal platform lock actions', () => {
  it('sells Market-locked outcomes immediately and blocks Market listing with an explanatory hint', async () => {
    const user = userEvent.setup()
    const onSellSelected = vi.fn()
    const onListSelected = vi.fn()
    renderModal({ onSellSelected, onListSelected })
    // Select the outcome by clicking its select-all control.
    await user.click(screen.getByRole('button', { name: /Select filtered/ }))
    const sell = screen.getByRole('button', { name: 'Sell selected to VAULT730' })
    expect(sell).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List selected' })).toBeDisabled()
    await user.click(sell)
    expect(onSellSelected).toHaveBeenCalledTimes(1)
    expect(onListSelected).not.toHaveBeenCalled()
  })

  it('blocks Vault sell for a Vault/Trade-scoped output lock while keeping Market listing enabled', async () => {
    const user = userEvent.setup()
    const onSellSelected = vi.fn()
    const onListSelected = vi.fn()
    renderModal({ lockScope: 'non_market', onSellSelected, onListSelected })
    await user.click(screen.getByRole('button', { name: /Select filtered/ }))
    expect(screen.getByRole('button', { name: 'Sell selected to VAULT730' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'List selected' })).toBeEnabled()
    expect(screen.getByText(/locked on Vault\/Trade until/i)).toBeInTheDocument()
  })

  it('enables both actions when outcomes are unlocked', async () => {
    const user = userEvent.setup()
    renderModal({ outcomesLocked: false })
    await user.click(screen.getByRole('button', { name: /Select filtered/ }))
    expect(screen.getByRole('button', { name: 'Sell selected to VAULT730' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List selected' })).toBeEnabled()
    expect(screen.queryByText(/locked on/i)).not.toBeInTheDocument()
  })

  it('parses the min-value filter with shared USD rules and rejects malformed decimals/scientific input', async () => {
    const user = userEvent.setup()
    const low = result().results[0]!
    const high: ContainerOutcome = {
      ...low,
      instance_id: 'inst_high',
      estimated_value_cents: 10_000,
      cost_basis_cents: 1_000,
      display_name: 'AK-47 | Redline',
    }
    renderModal({
      outcomesLocked: false,
      resultOverrides: { results: [{ ...low, estimated_value_cents: 500 }, high] },
    })
    const filter = screen.getByLabelText('Minimum result value in USD')
    const summary = () => screen.getByText(/Showing/)
    expect(summary()).toHaveTextContent('Showing 1–2 of 2')

    await user.type(filter, '$50.00')
    expect(summary()).toHaveTextContent('Showing 1–1 of 1 (filtered from 2)')

    for (const rejected of ['1.234', '1e2', '$0', '-5']) {
      await user.clear(filter)
      await user.type(filter, rejected)
      expect(summary(), `filter ${rejected} must be ignored`).toHaveTextContent('Showing 1–2 of 2')
    }

    await user.clear(filter)
    await user.type(filter, '0.01')
    expect(summary()).toHaveTextContent('Showing 1–2 of 2')

    await user.clear(filter)
    await user.type(filter, '$1,000')
    expect(summary()).toHaveTextContent('Showing 0 of 2')
  })
})
