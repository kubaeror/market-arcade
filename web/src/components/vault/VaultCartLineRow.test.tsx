import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { CheckoutLineView } from '../../api/types'
import type { CartPreviewMatch, VaultCartLine } from '../../lib/vaultCart'
import { VaultCartLineRow } from './VaultCartLineRow'

const line: VaultCartLine = {
  id: 'cart-1',
  sku: 'sticker-34_stack',
  instanceId: null,
  kind: 'stack',
  qty: 2,
  name: 'Sticker | Banana',
  variantLine: 'Stackable',
  image: 'sticker-34.webp',
  rarityColor: '#4b69ff',
  unitPriceCents: 36,
  promoId: null,
  stockLimit: 10,
}

const previewLine: CheckoutLineView = {
  index: 0,
  kind: 'stack',
  instance_id: null,
  sku: 'sticker-34_stack',
  qty: 2,
  unit_price_cents: 40,
  promo_id: null,
  promo_discount_bps: null,
  available: 24,
  valid: true,
  line_total_cents: 80,
  reason: null,
}

const match: CartPreviewMatch = {
  line: previewLine,
  change: {
    index: 0,
    sku: 'sticker-34_stack',
    display_name: 'Sticker | Banana',
    instance_id: null,
    expected_unit_price_cents: 36,
    current_unit_price_cents: 40,
    available: 24,
    reason: 'price_changed',
    message: 'Price for sticker-34_stack changed to 40 cents',
  },
}

describe('VaultCartLineRow', () => {
  it('renders structured checkout change copy instead of the raw server message', () => {
    render(
      <MemoryRouter>
        <VaultCartLineRow
          line={line}
          match={match}
          submitting={false}
          onClose={vi.fn()}
          onRemove={vi.fn()}
          onUpdateQty={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText(/Price changed/)).toBeInTheDocument()
    expect(screen.getByText(/\$0\.36/)).toBeInTheDocument()
    expect(screen.getAllByText(/\$0\.40/).length).toBeGreaterThan(0)
    expect(screen.queryByText(/sticker-34_stack/)).not.toBeInTheDocument()
    expect(screen.queryByText(/40 cents/)).not.toBeInTheDocument()
  })
})
