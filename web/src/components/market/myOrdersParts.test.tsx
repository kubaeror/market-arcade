import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import type { IcebergView, LadderView, OrderView } from '../../api/types'
import { describeOrder } from './myOrdersHelpers'
import { IcebergCard, LadderCard, OrdersTable } from './myOrdersParts'

const order: OrderView = {
  id: 'ord_00000001',
  owner_id: 'p_me',
  sku: 'crate-4669_stack',
  display_name: 'CS20 Case',
  side: 'buy',
  kind: 'limit',
  price_cents: 1_000,
  qty: 2,
  filled_qty: 0,
  remaining_qty: 2,
  status: 'open',
  created_at_ms: 1,
  updated_at_ms: 1,
  ladder_id: null,
  iceberg_id: null,
  escrow_cash_cents: 2_000,
  escrow_units: 0,
  filled_notional_cents: 0,
  average_fill_price_cents: null,
} as OrderView

const ladder: LadderView = {
  id: 'lad_00000001',
  owner_id: 'p_me',
  sku: 'sticker-34_stack',
  display_name: 'Sticker | Banana',
  side: 'sell',
  total_qty: 3,
  start_price_cents: 100,
  end_price_cents: 120,
  steps: 2,
  distribution: 'even',
  created_at_ms: 1,
  cancelled: false,
  cancelled_at_ms: null,
  status: 'open',
  filled_qty: 0,
  remaining_escrow_cents: 0,
  remaining_escrow_units: 3,
  children: [],
} as LadderView

const iceberg: IcebergView = {
  id: 'ice_00000001',
  owner_id: 'p_me',
  sku: 'skin-24736fc09703_fn_normal',
  display_name: 'AK-47 | Black Laminate (Factory New)',
  side: 'sell',
  price_cents: 10_000,
  tip_qty: 1,
  total_qty: 3,
  filled_qty: 0,
  hidden_qty: 2,
  current_order_id: 'ord_00000009',
  status: 'open',
  created_at_ms: 1,
  cancelled_at_ms: null,
} as IcebergView

describe('myOrdersParts naming', () => {
  it('renders order, ladder and iceberg catalog names instead of fallback SKU labels', () => {
    render(
      <MemoryRouter>
        <OrdersTable orders={[order]} />
        <LadderCard ladder={ladder} onCancel={() => undefined} cancelling={false} />
        <IcebergCard iceberg={iceberg} onClose={() => undefined} />
      </MemoryRouter>,
    )
    expect(screen.getByText('CS20 Case')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText('AK-47 | Black Laminate (Factory New)')).toBeInTheDocument()
    expect(screen.queryByText(/crate-4669_stack/)).not.toBeInTheDocument()
    expect(screen.queryByText(/sticker-34_stack/)).not.toBeInTheDocument()
    expect(screen.queryByText(/skin-24736fc09703_fn_normal/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })

  it('resolves cancel description names through the caller map when DTO names are absent', () => {
    const withoutName = { ...order, display_name: null }
    expect(describeOrder(withoutName, (sku) => (sku === 'crate-4669_stack' ? 'CS20 Case' : undefined))).toContain('CS20 Case')
    expect(describeOrder(withoutName, (sku) => (sku === 'crate-4669_stack' ? 'CS20 Case' : undefined))).not.toContain('crate-4669_stack')
  })
})
