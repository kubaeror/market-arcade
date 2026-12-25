import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { DEFAULT_TRADE_FILTERS, type TradeFilters } from '../../lib/tradeFilters'
import { TradeFilterSidebar } from './TradeFilterSidebar'

function renderSidebar(
  filters: TradeFilters,
  onChange = vi.fn(),
  onReset = vi.fn(),
) {
  return {
    onChange,
    onReset,
    ...render(
      <TradeFilterSidebar
        filters={filters}
        profileId="p_1"
        vaultBalanceCents={100_000}
        onChange={onChange}
        onReset={onReset}
      />,
    ),
  }
}

describe('TradeFilterSidebar search sync', () => {
  afterEach(() => {
    vi.useRealTimers()
  })

  it('does not let a delayed URL echo overwrite a newer cleared search draft', () => {
    vi.useFakeTimers()
    const onChange = vi.fn()
    const { rerender } = renderSidebar({ ...DEFAULT_TRADE_FILTERS }, onChange)
    const input = screen.getByLabelText('Search Trade inventory')
    fireEvent.change(input, { target: { value: 'sticker' } })
    act(() => {
      vi.advanceTimersByTime(250)
    })
    expect(onChange).toHaveBeenLastCalledWith({ search: 'sticker', page: 1 })

    // The user clears before the parent commits the URL echo for "sticker".
    fireEvent.change(input, { target: { value: '' } })
    rerender(
      <TradeFilterSidebar
        filters={{ ...DEFAULT_TRADE_FILTERS, search: 'sticker' }}
        profileId="p_1"
        vaultBalanceCents={100_000}
        onChange={onChange}
        onReset={vi.fn()}
      />,
    )
    expect(input).toHaveValue('')
    act(() => {
      vi.advanceTimersByTime(250)
    })
    expect(onChange).toHaveBeenLastCalledWith({ search: '', page: 1 })
  })

  it('syncs external reset/preset URL changes into the draft', () => {
    vi.useFakeTimers()
    const onChange = vi.fn()
    const { rerender } = renderSidebar(
      { ...DEFAULT_TRADE_FILTERS, search: 'sticker' },
      onChange,
    )
    const input = screen.getByLabelText('Search Trade inventory')
    expect(input).toHaveValue('sticker')
    rerender(
      <TradeFilterSidebar
        filters={{ ...DEFAULT_TRADE_FILTERS, search: '' }}
        profileId="p_1"
        vaultBalanceCents={100_000}
        onChange={onChange}
        onReset={vi.fn()}
      />,
    )
    expect(input).toHaveValue('')
  })
})
