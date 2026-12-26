import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { ExchangePreview } from '../../api/types'
import { TradeConfirmDialog } from './TradeConfirmDialog'

const preview: ExchangePreview = {
  partner: {
    id: 'trade_desk',
    actor_id: 'vault_trade_desk',
    kind: 'trade_desk',
    model: 'trade_desk',
    contact: null,
    profile_id: null,
    unlocked: true,
  },
  give_lines: [
    {
      side: 'give',
      instance_id: 'inst_1',
      sku: 'skin-ak47-redline_ft_normal',
      qty: 3,
      fvm_cents: 33,
      partner_value_cents: 32,
    },
  ],
  receive_lines: [
    {
      side: 'receive',
      instance_id: null,
      sku: 'sticker-34_stack',
      qty: 5,
      fvm_cents: 33,
      partner_value_cents: 33,
    },
  ],
  profile_gives_value_cents: 99,
  partner_gives_value_cents: 165,
  commission_bps: 300,
  commission_cents: 1,
  profile_topup_cents: 0,
  partner_topup_cents: 0,
  profile_required_vault_cents: 1,
  partner_required_vault_cents: 0,
  profile_vault_balance_cents: 100_000,
  partner_vault_balance_cents: 10_000_000,
  profile_can_afford: true,
  partner_can_afford: true,
  items_valid: true,
  decision: 'accept',
  counter_profile_topup_cents: null,
  reason: null,
  expires_at_ms: 2_000_000,
}

describe('TradeConfirmDialog', () => {
  it('summarizes give and receive line quantities', () => {
    render(
      <TradeConfirmDialog
        open
        partnerName="Trade Desk"
        preview={preview}
        submitError={null}
        loading={false}
        canSubmit
        onClose={vi.fn()}
        onConfirm={vi.fn()}
      />,
    )
    expect(screen.getByTestId('trade-confirm-give-lines')).toHaveTextContent(
      'AK-47 | Redline (Field-Tested) ×3',
    )
    expect(screen.getByTestId('trade-confirm-receive-lines')).toHaveTextContent('Sticker #34 ×5')
  })
})
