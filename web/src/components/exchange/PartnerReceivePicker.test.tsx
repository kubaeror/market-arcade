import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { PartnerInventoryItem } from '../../api/types'
import { PartnerReceivePicker } from './PartnerReceivePicker'

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => new Map(),
}))

describe('PartnerReceivePicker', () => {
  it('hides non-tradable partner items and explains the exclusion', () => {
    const items = [
      {
        kind: 'stack',
        instance_id: null,
        sku: 'sticker-34_stack',
        qty: 3,
        partner_value_cents: 100,
        fvm_cents: 90,
        sticker_count: 0,
      },
      {
        kind: 'stack',
        instance_id: null,
        sku: 'key-cs20_stack',
        qty: 2,
        partner_value_cents: 100,
        fvm_cents: 90,
        sticker_count: 0,
        tradable: false,
      },
    ] as unknown as PartnerInventoryItem[]
    render(
      <PartnerReceivePicker
        items={items}
        selection={{ instances: [], stacks: [] }}
        onChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable partner item hidden/i)
    expect(screen.queryByText(/CS20 Case Key/i)).not.toBeInTheDocument()
  })
})
