import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { BootstrapResponse } from '../../api/types'
import { NewProfileModal } from './NewProfileModal'

const bootstrap: BootstrapResponse = {
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  catalog_counts: {
    categories: 10,
    rarities: 13,
    collections: 19,
    base_items: 550,
    skus: 4108,
    containers: 29,
  },
  content_counts: {
    contacts: 12,
    quests: 271,
    titles: 28,
    world_events: 5,
    flash_events: 19,
    macro_events: 6,
    predictions: 9,
    rival_challenges: 8,
    firms: 28,
    office_items: 28,
  },
  categories: [],
  difficulties: [
    {
      id: 'casual',
      name: 'Casual',
      description: 'Gentler bots.',
      starting_market_cents: 100_000,
      starting_vault_cents: 100_000,
      seller_fee_tiers: [{ below_gross_cents: null, rate_bps: 300 }],
      vault_base_markup_bps: 1000,
      vault_base_buyback_margin_bps: 1200,
    },
    {
      id: 'standard',
      name: 'Standard',
      description: 'Balanced baseline.',
      starting_market_cents: 35_000,
      starting_vault_cents: 35_000,
      seller_fee_tiers: [{ below_gross_cents: null, rate_bps: 500 }],
      vault_base_markup_bps: 1600,
      vault_base_buyback_margin_bps: 1800,
    },
  ],
  clock: {
    tick_ms: 300_000,
    speed_presets: [1, 5],
    offline_catchup_speed: 1,
    heartbeat_seconds: 30,
    inactive_end_seconds: 30,
  },
  active_session: null,
  server_time_ms: 1_766_210_000_000,
}

describe('NewProfileModal', () => {
  it('submits once on a rapid double Enter and blocks resubmits while loading', async () => {
    const onSubmit = vi.fn()
    const user = userEvent.setup()
    const { rerender } = render(
      <NewProfileModal
        open
        bootstrap={bootstrap}
        loading={false}
        error={null}
        onClose={vi.fn()}
        onSubmit={onSubmit}
      />,
    )
    const input = screen.getByPlaceholderText('e.g. NovaTrader')
    await user.type(input, 'Nova')
    await user.keyboard('{Enter}{Enter}')
    expect(onSubmit).toHaveBeenCalledTimes(1)
    expect(onSubmit).toHaveBeenCalledWith({
      name: 'Nova',
      difficulty: 'standard',
      avatar: { initials: 'N', color: '#2e5d8f' },
    })

    rerender(
      <NewProfileModal
        open
        bootstrap={bootstrap}
        loading
        error={null}
        onClose={vi.fn()}
        onSubmit={onSubmit}
      />,
    )
    await user.keyboard('{Enter}')
    expect(onSubmit).toHaveBeenCalledTimes(1)
  })

  it('surfaces validation and derives avatar initials/color from the form', async () => {
    const onSubmit = vi.fn()
    const user = userEvent.setup()
    const { rerender } = render(
      <NewProfileModal
        open
        bootstrap={bootstrap}
        loading={false}
        error={null}
        onClose={vi.fn()}
        onSubmit={onSubmit}
      />,
    )
    const input = screen.getByPlaceholderText('e.g. NovaTrader')

    await user.clear(input)
    await user.keyboard('{Enter}')
    expect(await screen.findByRole('alert')).toHaveTextContent('Enter a profile name.')
    expect(screen.getByRole('button', { name: /Create & start/ })).toBeDisabled()

    await user.type(input, '  Kuba ')
    await user.click(screen.getByRole('radio', { name: /Casual/ }))
    await user.click(screen.getByRole('button', { name: /Choose avatar color #a34d7a/ }))
    await user.click(screen.getByRole('button', { name: /Create & start/ }))
    expect(onSubmit).toHaveBeenCalledWith({
      name: 'Kuba',
      difficulty: 'casual',
      avatar: { initials: 'K', color: '#a34d7a' },
    })

    // A failed parent mutation clears the synchronous lock so a retry can submit.
    rerender(
      <NewProfileModal
        open
        bootstrap={bootstrap}
        loading={false}
        error={new Error('name taken')}
        onClose={vi.fn()}
        onSubmit={onSubmit}
      />,
    )
    expect(await screen.findByText('name taken')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Create & start/ }))
    expect(onSubmit).toHaveBeenCalledTimes(2)
  })
})
