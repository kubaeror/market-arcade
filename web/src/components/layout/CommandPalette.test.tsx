import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary } from '../../api/types'
import { queryKeys } from '../../api/queryKeys'
import { CommandPalette } from './CommandPalette'

const { itemsMock, contactsMock } = vi.hoisted(() => ({
  itemsMock: vi.fn(),
  contactsMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  marketApi: { items: itemsMock },
  contactsApi: { list: contactsMock },
}))

function item(sku: string, name: string): MarketItemSummary {
  return {
    sku,
    name,
    category_name: 'Rifles',
    wear_name: 'Field-Tested',
    best_ask_cents: 1200,
    reference_price_cents: 1500,
    image: `${sku}.png`,
  } as MarketItemSummary
}

function LocationProbe() {
  const location = useLocation()
  return <div data-testid="location">{location.pathname + location.search}</div>
}

function renderPalette() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={['/']}>
        <CommandPalette open onClose={vi.fn()} onRedeem={vi.fn()} />
        <LocationProbe />
      </MemoryRouter>
    </QueryClientProvider>,
  )
  return client
}

beforeEach(() => {
  Element.prototype.scrollIntoView = vi.fn()
  itemsMock.mockReset()
  contactsMock.mockResolvedValue({ items: [] })
})

describe('CommandPalette keyboard navigation', () => {
  it('clamps the active selection when async results shrink and Enter opens the clamped option', async () => {
    const first = item('sku-a', 'Alpha Skin')
    const second = item('sku-b', 'Beta Skin')
    const third = item('sku-c', 'Gamma Skin')
    itemsMock.mockResolvedValue({
      items: [first, second, third],
      total: 3,
      revision: 1,
      world_time_ms: 0,
    })
    const client = renderPalette()
    const input = screen.getByRole('combobox', { name: 'Command palette search' })

    fireEvent.change(input, { target: { value: 'zzq' } })
    await waitFor(() =>
      expect(itemsMock).toHaveBeenCalledWith({ search: 'zzq', per_page: 6, page: 1 }),
    )
    await screen.findByRole('option', { name: /Gamma Skin/ })

    fireEvent.keyDown(input, { key: 'ArrowDown' })
    fireEvent.keyDown(input, { key: 'ArrowDown' })
    expect(screen.getByRole('option', { name: /Gamma Skin/ })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(input).toHaveAttribute('aria-activedescendant', 'palette-item_sku-c')

    act(() => {
      client.setQueryData(queryKeys.market.items({ search: 'zzq', per_page: 6, page: 1 }), {
        items: [first],
        total: 1,
        revision: 1,
        world_time_ms: 0,
      })
    })

    await waitFor(() => expect(screen.queryByRole('option', { name: /Gamma Skin/ })).toBeNull())
    expect(screen.getByRole('option', { name: /Alpha Skin/ })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(input).toHaveAttribute('aria-activedescendant', 'palette-item_sku-a')

    fireEvent.keyDown(input, { key: 'Enter' })
    expect(screen.getByTestId('location')).toHaveTextContent('/market/sku-a')
  })
})
