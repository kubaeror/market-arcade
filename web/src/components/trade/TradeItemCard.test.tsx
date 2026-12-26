import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { TradeCardData } from '../../lib/trade'
import { TradeItemCard } from './TradeItemCard'

const base: TradeCardData = {
  kind: 'instance',
  instance_id: 'inst_1',
  sku: 'skin-x_fn_stattrak',
  qty: 1,
  name: 'AK-47 | Test Skin',
  image: 'skin-x.png',
  rarity_color: '#eb4b4b',
  wear: 'fn',
  edition: 'stattrak',
  float_micro: 67_300,
  stickers: [
    { slot: 0, sticker_sku: 'sticker-34_stack', name: 'Sticker | Banana', image: 'sticker-34.png' },
  ],
  sticker_count: 1,
  price_cents: 9_700,
  reference_price_cents: 10_000,
  discount_vs_reference_bps: 300,
  below_steam: true,
  unlock_at_ms: null,
  locked: false,
}

describe('TradeItemCard', () => {
  it('renders sticker thumbnails, 4:3 image, lock badge, ST variant line and below-Steam price', () => {
    render(
      <TradeItemCard
        item={base}
        mode="site"
        selected={false}
        worldTimeMs={1_700_006_400_000}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByTestId('trade-item-card')).toHaveAttribute('data-mode', 'site')
    expect(screen.getByTestId('trade-item-card')).toHaveAttribute('data-card-mode', 'trade')
    expect(screen.getByText('ST / FN / 0.0673')).toBeInTheDocument()
    expect(screen.getByText('$97.00')).toBeInTheDocument()
    expect(screen.getByText(/Below Steam/)).toBeInTheDocument()
    expect(screen.getByText(/Steam \$100\.00/)).toBeInTheDocument()
    expect(screen.getByTitle('Sticker | Banana')).toBeInTheDocument()
    expect(document.querySelector('img[src="/images/sticker-34.png"]')).toBeTruthy()
    expect(document.querySelector('img[src="/images/skin-x.png"]')).toBeTruthy()
    expect(screen.queryByText(/Bid|Ask|Spread|FVM|Place bid/)).not.toBeInTheDocument()
  })

  it('shows normal wear/float and stack ×N variant lines, and toggles selection', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    const { rerender } = render(
      <TradeItemCard
        item={{ ...base, edition: 'normal', locked: false, sticker_count: 0, stickers: [] }}
        mode="site"
        selected={false}
        worldTimeMs={1_700_006_400_000}
        onToggle={onToggle}
      />,
    )
    expect(screen.getByText('FN / 0.0673')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Add.*AK-47 \| Test Skin/ }))
    expect(onToggle).toHaveBeenCalledTimes(1)

    rerender(
      <TradeItemCard
        item={{
          ...base,
          kind: 'stack',
          instance_id: null,
          name: 'Sticker | Banana',
          wear: null,
          edition: null,
          float_micro: null,
          qty: 12,
          unlock_at_ms: null,
          locked: false,
          price_cents: 33,
          reference_price_cents: 34,
          below_steam: true,
          sticker_count: 0,
          stickers: [],
        }}
        mode="site"
        selected
        worldTimeMs={1_700_006_400_000}
        onToggle={onToggle}
        onQtyChange={vi.fn()}
      />,
    )
    expect(screen.getByText('×12')).toBeInTheDocument()
  })

  it('shows the actual selected stack quantity in the stepper and readout', async () => {
    const user = userEvent.setup()
    const onQtyChange = vi.fn()
    render(
      <TradeItemCard
        item={{
          ...base,
          kind: 'stack',
          instance_id: null,
          name: 'Sticker | Banana',
          wear: null,
          edition: null,
          float_micro: null,
          qty: 12,
          stickers: [],
          sticker_count: 0,
          price_cents: 33,
          reference_price_cents: 34,
          below_steam: true,
        }}
        mode="site"
        selected
        selectedQty={4}
        worldTimeMs={1_700_006_400_000}
        onToggle={vi.fn()}
        onQtyChange={onQtyChange}
        maxQty={12}
      />,
    )
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 4 of 12')
    expect(screen.getByLabelText('Sticker | Banana quantity')).toHaveValue('4')
    await user.click(screen.getByRole('button', { name: /Decrease sticker \| banana quantity/i }))
    expect(onQtyChange).toHaveBeenCalledWith(3)
  })

  it('clamps the selected readout to refreshed stock and hides the stepper when sold out', () => {
    const stack = {
      ...base,
      kind: 'stack',
      instance_id: null,
      name: 'Sticker | Banana',
      wear: null,
      edition: null,
      float_micro: null,
      qty: 12,
      stickers: [],
      sticker_count: 0,
      price_cents: 33,
      reference_price_cents: 34,
      below_steam: true,
    }
    const { rerender } = render(
      <TradeItemCard
        item={stack}
        mode="site"
        selected
        selectedQty={5}
        maxQty={3}
        worldTimeMs={1_700_006_400_000}
        onToggle={vi.fn()}
        onQtyChange={vi.fn()}
      />,
    )
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 3 of 3')
    expect(screen.getByLabelText('Sticker | Banana quantity')).toHaveValue('3')

    rerender(
      <TradeItemCard
        item={{ ...stack, qty: 0 }}
        mode="site"
        selected
        selectedQty={5}
        maxQty={0}
        worldTimeMs={1_700_006_400_000}
        onToggle={vi.fn()}
        onQtyChange={vi.fn()}
      />,
    )
    expect(screen.queryByTestId('trade-selected-qty')).not.toBeInTheDocument()
  })

  it('exposes inspect and favorite overlay actions without toggling selection', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    const onInspect = vi.fn()
    const onToggleFavorite = vi.fn()
    render(
      <TradeItemCard
        item={base}
        mode="site"
        selected={false}
        worldTimeMs={1_700_006_400_000}
        onToggle={onToggle}
        favorite
        onInspect={onInspect}
        onToggleFavorite={onToggleFavorite}
        bulkMode
      />,
    )
    expect(screen.getByTestId('trade-card-checkbox')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Inspect AK-47 \| Test Skin/ }))
    expect(onInspect).toHaveBeenCalledTimes(1)
    await user.click(screen.getByRole('button', { name: /Remove AK-47 \| Test Skin from favorites/ }))
    expect(onToggleFavorite).toHaveBeenCalledTimes(1)
    expect(onToggle).not.toHaveBeenCalled()
  })

  it('opens inspect from a focused card with I or Enter', async () => {
    const user = userEvent.setup()
    const onInspect = vi.fn()
    const { container } = render(
      <TradeItemCard
        item={base}
        mode="site"
        selected={false}
        worldTimeMs={1_700_006_400_000}
        onToggle={vi.fn()}
        onInspect={onInspect}
      />,
    )
    const card = container.querySelector('[data-testid="trade-item-card"]') as HTMLElement
    card.focus()
    await user.keyboard('i')
    expect(onInspect).toHaveBeenCalledTimes(1)
    await user.keyboard('{Enter}')
    expect(onInspect).toHaveBeenCalledTimes(2)
  })

  it('disables Vault/Trade-locked and legacy-both cards with a per-platform label', () => {
    const now = 1_700_006_400_000
    const unlockAt = now + 42 * 60_000
    const { rerender } = render(
      <TradeItemCard
        item={{ ...base, locked: true, unlock_at_ms: unlockAt }}
        mode="site"
        selected={false}
        worldTimeMs={now}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: /Add.*AK-47/ })).toBeDisabled()
    expect(screen.getByText('Locked · 42 min')).toBeInTheDocument()
    expect(screen.getByLabelText(/Locked until/)).toBeInTheDocument()

    rerender(
      <TradeItemCard
        item={{
          ...base,
          locked: true,
          lock_scope: 'non_market',
          locked_market: false,
          locked_non_market: true,
          unlock_at_ms: unlockAt,
        }}
        mode="site"
        selected={false}
        worldTimeMs={now}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: /Add.*AK-47/ })).toBeDisabled()
    expect(screen.getByText('Locked on Vault/Trade · 42 min')).toBeInTheDocument()
  })

  it('allows a Market-only locked item in the Platform 2 trade workspace with a clear badge', () => {
    const now = 1_700_006_400_000
    render(
      <TradeItemCard
        item={{
          ...base,
          locked: true,
          lock_scope: 'market',
          locked_market: true,
          locked_non_market: false,
          unlock_at_ms: now + 42 * 60_000,
        }}
        mode="inventory"
        selected={false}
        worldTimeMs={now}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: /Add.*AK-47/ })).toBeEnabled()
    expect(screen.getByText('Locked on Market · 42 min')).toBeInTheDocument()
  })
})
