import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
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
      display_name: 'AK-47 | Redline (Field-Tested)',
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
      display_name: 'Sticker | Banana',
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
    expect(screen.getByTestId('trade-confirm-receive-lines')).toHaveTextContent(
      'Sticker | Banana ×5',
    )
    expect(screen.queryByText(/sticker-34_stack/)).not.toBeInTheDocument()
  })

  it('resolves give and receive line names from a caller name map when payload names are absent', () => {
    const previewWithoutNames: ExchangePreview = {
      ...preview,
      give_lines: [{ ...preview.give_lines[0]!, display_name: null }],
      receive_lines: [{ ...preview.receive_lines[0]!, display_name: null }],
    }
    render(
      <TradeConfirmDialog
        open
        partnerName="Trade Desk"
        preview={previewWithoutNames}
        submitError={null}
        loading={false}
        canSubmit
        onClose={vi.fn()}
        onConfirm={vi.fn()}
        nameForSku={(sku) =>
          sku === 'skin-ak47-redline_ft_normal'
            ? 'AK-47 | Redline (Field-Tested)'
            : 'Sticker | Banana'
        }
      />,
    )
    expect(screen.getByTestId('trade-confirm-give-lines')).toHaveTextContent(
      'AK-47 | Redline (Field-Tested) ×3',
    )
    expect(screen.getByTestId('trade-confirm-receive-lines')).toHaveTextContent(
      'Sticker | Banana ×5',
    )
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })

  it('aggregates 40 identical give lines into one real-name line summing qty', () => {
    const lines = Array.from({ length: 40 }, (_, index) => ({
      side: 'give' as const,
      instance_id: `inst_${index + 1}`,
      sku: 'skin-ak47-redline_ft_normal',
      display_name: 'AK-47 | Redline (Field-Tested)',
      qty: 1,
      fvm_cents: 33,
      partner_value_cents: 32,
    }))
    render(
      <TradeConfirmDialog
        open
        partnerName="Trade Desk"
        preview={{ ...preview, give_lines: lines, receive_lines: [] }}
        submitError={null}
        loading={false}
        canSubmit
        onClose={vi.fn()}
        onConfirm={vi.fn()}
      />,
    )
    const give = screen.getByTestId('trade-confirm-give-lines')
    const rows = within(give).getAllByTestId('trade-confirm-line')
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveTextContent('AK-47 | Redline (Field-Tested) ×40')
    expect(give).not.toHaveTextContent(/Skin #|skin-ak47-redline|inst_1/)
  })

  it('sums mixed give/receive lines per SKU and keeps server totals', () => {
    const previewMixed: ExchangePreview = {
      ...preview,
      give_lines: [
        {
          side: 'give',
          instance_id: 'inst_a',
          sku: 'skin-a_fn_normal',
          display_name: 'Item A',
          qty: 1,
          fvm_cents: 10,
          partner_value_cents: 10,
        },
        {
          side: 'give',
          instance_id: 'inst_b',
          sku: 'skin-a_fn_normal',
          display_name: 'Item A',
          qty: 2,
          fvm_cents: 10,
          partner_value_cents: 10,
        },
        {
          side: 'give',
          instance_id: 'inst_c',
          sku: 'skin-b_fn_normal',
          display_name: 'Item B',
          qty: 1,
          fvm_cents: 20,
          partner_value_cents: 20,
        },
      ],
      receive_lines: [
        {
          side: 'receive',
          instance_id: 'inst_r1',
          sku: 'skin-r_fn_normal',
          display_name: 'Received Item',
          qty: 1,
          fvm_cents: 30,
          partner_value_cents: 30,
        },
        {
          side: 'receive',
          instance_id: 'inst_r2',
          sku: 'skin-r_fn_normal',
          display_name: 'Received Item',
          qty: 1,
          fvm_cents: 30,
          partner_value_cents: 30,
        },
      ],
      profile_gives_value_cents: 40,
      partner_gives_value_cents: 60,
      commission_cents: 2,
    }
    render(
      <TradeConfirmDialog
        open
        partnerName="Trade Desk"
        preview={previewMixed}
        submitError={null}
        loading={false}
        canSubmit
        onClose={vi.fn()}
        onConfirm={vi.fn()}
      />,
    )
    const giveRows = within(screen.getByTestId('trade-confirm-give-lines')).getAllByTestId(
      'trade-confirm-line',
    )
    expect(giveRows).toHaveLength(2)
    expect(giveRows[0]).toHaveTextContent('Item A ×3')
    expect(giveRows[1]).toHaveTextContent('Item B ×1')
    const receiveRows = within(
      screen.getByTestId('trade-confirm-receive-lines'),
    ).getAllByTestId('trade-confirm-line')
    expect(receiveRows).toHaveLength(1)
    expect(receiveRows[0]).toHaveTextContent('Received Item ×2')
    const totals = screen.getByTestId('trade-confirm-totals')
    expect(totals).toHaveTextContent('$0.40')
    expect(totals).toHaveTextContent('$0.60')
    expect(totals).toHaveTextContent('$0.02')
  })
})

describe('TradeConfirmDialog large-group usability (U01)', () => {
  const longPreview: ExchangePreview = {
    ...preview,
    give_lines: Array.from({ length: 60 }, (_, index) => ({
      side: 'give' as const,
      instance_id: `inst_long_${index + 1}`,
      sku: `skin-long-${index + 1}_fn_normal`,
      display_name: `Long Group Item ${index + 1}`,
      qty: 1,
      fvm_cents: 100,
      partner_value_cents: 100,
    })),
    receive_lines: [
      {
        side: 'receive',
        instance_id: null,
        sku: 'sticker-34_stack',
        display_name: 'Sticker | Banana',
        qty: 5,
        fvm_cents: 33,
        partner_value_cents: 33,
      },
    ],
    profile_gives_value_cents: 6_000,
    partner_gives_value_cents: 165,
  }

  it('keeps a bounded scroll region, sticky totals/actions and accessible labels', () => {
    render(
      <TradeConfirmDialog
        open
        partnerName="Trade Desk"
        preview={longPreview}
        submitError={null}
        loading={false}
        canSubmit
        onClose={vi.fn()}
        onConfirm={vi.fn()}
      />,
    )
    const dialog = screen.getByRole('dialog')
    expect(dialog).toHaveAttribute('aria-modal', 'true')
    const totals = screen.getByTestId('trade-confirm-totals')
    const scroll = screen.getByTestId('trade-confirm-lines-scroll')
    expect(scroll).toHaveAttribute('tabindex', '0')
    expect(scroll).toHaveAttribute('aria-label')
    expect(scroll.className).toMatch(/overflow-y-auto/)
    expect(scroll.className).toMatch(/max-h-/)
    expect(scroll.className).toMatch(/min-w-0/)
    expect(totals.contains(scroll)).toBe(false)
    expect(scroll.contains(totals)).toBe(false)
    expect(within(scroll).getAllByTestId('trade-confirm-line')).toHaveLength(61)
    expect(screen.getByRole('button', { name: 'Confirm trade' })).toBeVisible()
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeVisible()
    expect(screen.queryByText(/skin-long-1_fn_normal|Skin #/)).not.toBeInTheDocument()
    // 360px-safe wrapping classes: rows can shrink/break and never force overflow.
    for (const row of within(scroll).getAllByTestId('trade-confirm-line')) {
      expect(row.className).toMatch(/min-w-0/)
    }
  })

  it('traps focus, closes on Escape and keeps actions reachable with keyboard', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    const onConfirm = vi.fn()
    render(
      <TradeConfirmDialog
        open
        partnerName="Trade Desk"
        preview={longPreview}
        submitError={null}
        loading={false}
        canSubmit
        onClose={onClose}
        onConfirm={onConfirm}
      />,
    )
    const dialog = screen.getByRole('dialog')
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true)
    })
    const confirm = screen.getByRole('button', { name: 'Confirm trade' })
    confirm.focus()
    await user.tab()
    expect(dialog.contains(document.activeElement)).toBe(true)
    await user.tab({ shift: true })
    expect(dialog.contains(document.activeElement)).toBe(true)
    await user.keyboard('{Escape}')
    expect(onClose).toHaveBeenCalledTimes(1)
    await user.click(confirm)
    expect(onConfirm).toHaveBeenCalledTimes(1)
  })
})
