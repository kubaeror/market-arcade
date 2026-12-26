import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { QuietGivePanel } from './QuietGivePanel'

const sticker: InventoryItem = {
  kind: 'stack',
  id: 'stk_sticker',
  instance_id: null,
  stack_id: 'stk_sticker',
  sku: 'sticker-34_stack',
  base_id: 'sticker-34',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  image: 'sticker.png',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_common',
  rarity_name: 'Consumer Grade',
  rarity_color: '#b0c3d9',
  collection: null,
  collection_name: null,
  qty: 2,
  float_micro: null,
  wear: null,
  wear_name: null,
  edition: null,
  pattern_label: null,
  pattern_tier: null,
  stickers: [],
  locked: false,
  lock_kind: null,
  unlock_at_ms: null,
  escrow_order_id: null,
  status: 'available',
  cost_basis_cents: 60,
  unit_cost_cents: 30,
  value_cents: 66,
  unit_value_cents: 33,
  pnl_cents: 6,
  acquired_at_ms: 1,
  source: 'vault',
  locker_id: null,
  effective_locker_id: null,
  tags: [],
  provenance_eligible: false,
}

describe('QuietGivePanel excluded-count note', () => {
  it('reports hidden non-tradable inventory items from the shared picker', () => {
    render(
      <QuietGivePanel
        mode="general"
        indication={null}
        indicationQty={1}
        onIndicationQtyChange={vi.fn()}
        lockedForIndication={false}
        onClear={vi.fn()}
        profileTopup=""
        onProfileTopupChange={vi.fn()}
        profileTopupError={null}
        bidQty={0}
        inventory={[sticker]}
        indicationInventory={[]}
        excludedNonTradableCount={2}
        give={{ instances: [], stacks: [] }}
        onGiveChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('note')).toHaveTextContent(/2 non-tradable items hidden/i)
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Reset deal' })).toBeInTheDocument()
  })
})
