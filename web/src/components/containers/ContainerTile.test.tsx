import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { ContainerTile as ContainerTileModel } from '../../lib/containers'
import { ContainerTileCard } from './ContainerTile'

function makeTile(overrides: Partial<ContainerTileModel> = {}): ContainerTileModel {
  return {
    sku: 'crate-4669_stack',
    containerId: 'crate-4669',
    name: 'CS20 Case',
    image: 'crate-4669.png',
    rarity: 'rarity_common',
    rarityName: 'Base Grade',
    rarityColor: '#b0c3d9',
    categoryName: 'Cases & Capsules',
    containerType: 'case',
    requiresKey: true,
    keySku: 'key-cs20_stack',
    qty: 4,
    keysOwned: 2,
    opensAvailable: 2,
    evPerOpenCents: 150,
    unitValueCents: 100,
    locked: false,
    stackIds: ['stk_1'],
    ...overrides,
  }
}

describe('ContainerTileCard', () => {
  it('shows missing-key state with a Find keys link and disables open actions', () => {
    render(
      <MemoryRouter>
        <ContainerTileCard
          tile={makeTile({ keysOwned: 0, opensAvailable: 0 })}
          onOpen={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText(/Missing key/i)).toBeInTheDocument()
    const findKeys = screen.getByRole('link', { name: /Find keys in VAULT730/i })
    expect(findKeys).toHaveAttribute('href', '/vault?search=key-cs20_stack')
    expect(screen.getByRole('button', { name: 'Open 1' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Open all possible' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Open keyless' })).toBeDisabled()
  })

  it('constrains the quantity stepper and builds open requests for each action', () => {
    const onOpen = vi.fn()
    render(
      <MemoryRouter>
        <ContainerTileCard
          tile={makeTile({ requiresKey: false, keySku: null, keysOwned: 0, qty: 10, opensAvailable: 10 })}
          onOpen={onOpen}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText(/Open quantity \(1–10\)/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open keyless' })).toBeEnabled()

    fireEvent.click(screen.getByRole('button', { name: 'Open 1' }))
    expect(onOpen).toHaveBeenLastCalledWith({
      sku: 'crate-4669_stack',
      qty: 1,
      all_possible: false,
    })

    fireEvent.click(screen.getByRole('button', { name: 'Open all possible' }))
    expect(onOpen).toHaveBeenLastCalledWith({
      sku: 'crate-4669_stack',
      qty: null,
      all_possible: true,
    })

    fireEvent.click(screen.getByRole('button', { name: 'Open keyless' }))
    expect(onOpen).toHaveBeenLastCalledWith({
      sku: 'crate-4669_stack',
      qty: null,
      all_possible: true,
    })

    fireEvent.click(screen.getByRole('button', { name: 'Open N' }))
    expect(onOpen).toHaveBeenLastCalledWith({
      sku: 'crate-4669_stack',
      qty: 1,
      all_possible: false,
    })
  })

  it('uses server preview max_bulk_open and max_opens limits for the stepper and requests', () => {
    const onOpen = vi.fn()
    render(
      <MemoryRouter>
        <ContainerTileCard
          tile={makeTile({ requiresKey: false, keySku: null, keysOwned: 0, qty: 120, opensAvailable: 120 })}
          serverLimits={{ maxBulkOpen: 10, maxOpens: 7 }}
          onOpen={onOpen}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText(/Open quantity \(1–7\)/)).toBeInTheDocument()
    const input = screen.getByRole('textbox', { name: /Open quantity for CS20 Case/i })
    fireEvent.change(input, { target: { value: '50' } })
    fireEvent.blur(input)
    expect((input as HTMLInputElement).value).toBe('7')
    fireEvent.click(screen.getByRole('button', { name: 'Open N' }))
    expect(onOpen).toHaveBeenLastCalledWith({
      sku: 'crate-4669_stack',
      qty: 7,
      all_possible: false,
    })
  })
})
