import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { CheckoutPreviewResponse } from '../../api/types'
import { CartConflictModal } from './CartConflictModal'
import { conflictConfirmable } from './cartConflict'

function conflictPreview(overrides: Partial<CheckoutPreviewResponse> = {}): CheckoutPreviewResponse {
  return {
    revision: 4,
    world_time_ms: 1_766_210_000_000,
    lines: [
      {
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
      },
    ],
    changed_lines: [
      {
        index: 0,
        sku: 'sticker-34_stack',
        instance_id: null,
        expected_unit_price_cents: 36,
        current_unit_price_cents: 40,
        available: 24,
        reason: 'price_changed',
        message: 'Price for sticker-34_stack changed to $0.40',
      },
    ],
    total_cents: 80,
    expected_total_cents: 72,
    total_changed: true,
    all_available: true,
    balance_cents: 1_000,
    sufficient: true,
    shortfall_cents: 0,
    item_count: 2,
    requires_confirmation: true,
    ...overrides,
  }
}

describe('CartConflictModal', () => {
  it('lists changed lines and the new total, requiring explicit confirm or return', () => {
    const onConfirm = vi.fn()
    const onReturn = vi.fn()
    render(
      <CartConflictModal
        open
        preview={conflictPreview()}
        onConfirm={onConfirm}
        onReturn={onReturn}
      />,
    )

    expect(screen.getByText('Prices or stock changed')).toBeInTheDocument()
    expect(screen.getByText('Price for sticker-34_stack changed to $0.40')).toBeInTheDocument()
    expect(screen.getByText('Price changed')).toBeInTheDocument()
    expect(screen.queryByText('price changed')).not.toBeInTheDocument()
    expect(screen.getByText('$0.72')).toBeInTheDocument()
    expect(screen.getAllByText('$0.80').length).toBeGreaterThan(0)
    expect(screen.getByRole('button', { name: /Confirm new total · \$0\.80/ })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Return to cart' })).toBeEnabled()

    fireEvent.click(screen.getByRole('button', { name: /Confirm new total · \$0\.80/ }))
    expect(onConfirm).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('button', { name: 'Return to cart' }))
    expect(onReturn).toHaveBeenCalledTimes(1)
  })

  it('disables confirmation when a line is out of stock in the requested quantity', () => {
    const preview = conflictPreview({
      lines: [
        {
          index: 0,
          kind: 'stack',
          instance_id: null,
          sku: 'sticker-34_stack',
          qty: 2,
          unit_price_cents: 40,
          promo_id: null,
          promo_discount_bps: null,
          available: 1,
          valid: false,
          line_total_cents: 80,
          reason: 'out_of_stock',
        },
      ],
      changed_lines: [
        {
          index: 0,
          sku: 'sticker-34_stack',
          instance_id: null,
          expected_unit_price_cents: 36,
          current_unit_price_cents: 40,
          available: 1,
          reason: 'out_of_stock',
          message: 'Only 1 left in stock',
        },
      ],
      all_available: false,
    })
    expect(conflictConfirmable(preview)).toBe(false)
    render(
      <CartConflictModal
        open
        preview={preview}
        onConfirm={vi.fn()}
        onReturn={vi.fn()}
      />,
    )
    expect(screen.getByText(/no longer available in the requested quantity/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Confirm new total/ })).toBeDisabled()
  })

  it('shows the balance shortfall and blocks confirm when insufficient', () => {
    const preview = conflictPreview({
      balance_cents: 50,
      sufficient: false,
      shortfall_cents: 30,
    })
    render(
      <CartConflictModal
        open
        preview={preview}
        onConfirm={vi.fn()}
        onReturn={vi.fn()}
      />,
    )
    expect(screen.getByText(/Vault Balance is short by \$0\.30/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Confirm new total/ })).toBeDisabled()
  })

  it('handles bulk floatless preview lines in conflict review and confirmability', () => {
    const preview = conflictPreview({
      lines: [
        {
          index: 0,
          kind: 'bulk',
          instance_id: null,
          sku: 'knife-vanilla_fn_normal',
          qty: 2,
          unit_price_cents: 10_000,
          promo_id: null,
          promo_discount_bps: null,
          available: 3,
          valid: true,
          line_total_cents: 20_000,
          reason: null,
        },
      ],
      changed_lines: [
        {
          index: 0,
          sku: 'knife-vanilla_fn_normal',
          instance_id: null,
          expected_unit_price_cents: 9_000,
          current_unit_price_cents: 10_000,
          available: 3,
          reason: 'price_changed',
          message: 'Knife price changed',
        },
      ],
      total_cents: 20_000,
      expected_total_cents: 18_000,
    })
    expect(conflictConfirmable(preview)).toBe(true)
    render(
      <CartConflictModal
        open
        preview={preview}
        onConfirm={vi.fn()}
        onReturn={vi.fn()}
      />,
    )
    expect(screen.getByText('Knife price changed')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Confirm new total · \$200\.00/ })).toBeEnabled()
  })
})
