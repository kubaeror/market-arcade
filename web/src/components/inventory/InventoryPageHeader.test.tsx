import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { InventoryResponse } from '../../api/types'
import { DEFAULT_INVENTORY_FILTERS } from '../../lib/inventoryFilters'
import { InventoryPageHeader } from './InventoryPageHeader'

describe('InventoryPageHeader', () => {
  it('renders the compact shared PageHeader with live summary instead of a gradient hero', () => {
    const { container } = render(
      <InventoryPageHeader
        data={{ lockers: [{ id: 'locker_1', name: 'Trade Locker' }] } as unknown as InventoryResponse}
        filters={{ ...DEFAULT_INVENTORY_FILTERS, lockerId: 'locker_1' }}
        filteredCount={3}
        summary={{ totalUnits: 5, totalValueCents: 12_345 }}
        fetching
      />,
    )
    expect(screen.getByRole('heading', { level: 1, name: 'Inventory' })).toBeInTheDocument()
    expect(screen.getByText('Syncing valuations…')).toBeInTheDocument()
    expect(screen.getByTestId('inventory-header')).toHaveTextContent('3 entries shown')
    expect(screen.getByText('Locker · Trade Locker')).toBeInTheDocument()
    expect(screen.getByText('$123.45')).toBeInTheDocument()
    expect(container.querySelector('[data-hero-gradient]')).toBeNull()
    expect(container.querySelector('.hero-surface')).toBeNull()
  })
})
