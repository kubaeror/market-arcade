import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { CheckoutPreviewResponse } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { VaultBuyNowModal, type BuyNowTarget } from './VaultBuyNowModal'

const { previewMock } = vi.hoisted(() => ({ previewMock: vi.fn() }))

vi.mock('../../api/endpoints', () => ({
  vaultApi: {
    checkoutPreview: previewMock,
    checkout: vi.fn(),
  },
}))

function preview(overrides: Partial<CheckoutPreviewResponse> = {}): CheckoutPreviewResponse {
  return {
    revision: 5,
    world_time_ms: 1_766_210_000_000,
    lines: [
      {
        index: 0,
        kind: 'stack',
        instance_id: null,
        sku: 'sticker-34_stack',
        qty: 1,
        unit_price_cents: 48,
        promo_id: 'promo_1',
        promo_discount_bps: 5_151,
        promo_available_units: 2,
        promo_qty_limit: 10,
        available: 2,
        valid: true,
        line_total_cents: 48,
        reason: null,
      },
    ],
    changed_lines: [],
    total_cents: 48,
    expected_total_cents: 48,
    total_changed: false,
    all_available: true,
    balance_cents: 100_000,
    sufficient: true,
    shortfall_cents: 0,
    item_count: 1,
    requires_confirmation: false,
    ...overrides,
  }
}

function renderModal(overrides: Partial<BuyNowTarget> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <MemoryRouter>
          <VaultBuyNowModal
            open
            target={{
              sku: 'sticker-34_stack',
              qty: 1,
              unitPriceCents: 48,
              name: 'Sticker | Banana',
              ...overrides,
            }}
            onClose={() => undefined}
          />
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('VaultBuyNowModal promo stock', () => {
  beforeEach(() => {
    previewMock.mockReset()
  })

  it('shows effective promo stock in the checkout preview', async () => {
    previewMock.mockResolvedValueOnce(preview())
    renderModal()
    expect(await screen.findByText('2 of 10 left at promo price')).toBeInTheDocument()
    expect(screen.queryByText(/remaining/)).not.toBeInTheDocument()
  })

  it('shows structured checkout conflict rows with catalog names, not raw server messages', async () => {
    previewMock.mockResolvedValueOnce(
      preview({
        lines: [
          {
            ...preview().lines[0]!,
            unit_price_cents: 50,
            line_total_cents: 50,
          },
        ],
        changed_lines: [
          {
            index: 0,
            sku: 'sticker-34_stack',
            display_name: 'Sticker | Banana',
            instance_id: null,
            expected_unit_price_cents: 48,
            current_unit_price_cents: 50,
            available: 2,
            reason: 'price_changed',
            message: 'Price for sticker-34_stack changed to 50 cents',
          },
        ],
        total_cents: 50,
        expected_total_cents: 48,
        total_changed: true,
        requires_confirmation: true,
      }),
    )
    renderModal()
    expect(await screen.findByText(/Price or stock changed/)).toBeInTheDocument()
    expect(screen.getAllByText(/Sticker \| Banana/).length).toBeGreaterThanOrEqual(2)
    expect(screen.getByText(/\$0\.48/)).toBeInTheDocument()
    expect(screen.getAllByText(/\$0\.50/).length).toBeGreaterThan(0)
    expect(screen.queryByText(/sticker-34_stack/)).not.toBeInTheDocument()
    expect(screen.queryByText(/50 cents/)).not.toBeInTheDocument()
  })

  it('shows Promo sold out when the preview effective units hit zero', async () => {
    previewMock.mockResolvedValueOnce(
      preview({
        lines: [
          {
            index: 0,
            kind: 'stack',
            instance_id: null,
            sku: 'sticker-34_stack',
            qty: 1,
            unit_price_cents: 48,
            promo_id: 'promo_1',
            promo_discount_bps: 5_151,
            promo_available_units: 0,
            promo_qty_limit: 10,
            available: 0,
            valid: false,
            line_total_cents: 48,
            reason: 'promo_changed',
          },
        ],
        all_available: false,
        requires_confirmation: true,
      }),
    )
    renderModal()
    expect(await screen.findAllByText('Promo sold out')).not.toHaveLength(0)
  })

  it('keeps SKU promo stock separate from an unavailable unique instance line', async () => {
    previewMock.mockResolvedValueOnce(
      preview({
        lines: [
          {
            index: 0,
            kind: 'instance',
            instance_id: 'inst_house_1',
            sku: 'skin-x_fn_normal',
            qty: 1,
            unit_price_cents: 56_400,
            promo_id: 'promo_1',
            promo_discount_bps: 5_151,
            promo_available_units: 2,
            promo_qty_limit: 10,
            available: 0,
            valid: false,
            line_total_cents: 56_400,
            reason: 'instance_unavailable',
          },
        ],
        all_available: false,
        requires_confirmation: true,
      }),
    )
    renderModal()
    expect(await screen.findByText('2 of 10 left at promo price')).toBeInTheDocument()
    expect(screen.getByText(/no longer available in the requested quantity/)).toBeInTheDocument()
    expect(screen.queryByText('Promo sold out')).not.toBeInTheDocument()
  })

  it('renders bulk quantity targets, promo fallback availability and Bulk badge', async () => {
    previewMock.mockResolvedValueOnce(
      preview({
        lines: [
          {
            index: 0,
            kind: 'bulk',
            instance_id: null,
            sku: 'knife-vanilla_fn_normal',
            qty: 3,
            unit_price_cents: 10_000,
            promo_id: 'promo_1',
            promo_discount_bps: 1_000,
            promo_available_units: null,
            promo_qty_limit: 10,
            available: 2,
            valid: true,
            line_total_cents: 30_000,
            reason: null,
          },
        ],
        total_cents: 30_000,
        expected_total_cents: 30_000,
        item_count: 3,
      }),
    )
    renderModal({
      sku: 'knife-vanilla_fn_normal',
      qty: 3,
      unitPriceCents: 10_000,
      name: '★ Knife',
      bulk: true,
    })
    expect(await screen.findByText('2 of 10 left at promo price')).toBeInTheDocument()
    expect(screen.getByText('Bulk')).toBeInTheDocument()
    expect(screen.getByText(/3 units/)).toBeInTheDocument()
    expect(previewMock).toHaveBeenCalledWith({
      items: [
        {
          sku: 'knife-vanilla_fn_normal',
          qty: 3,
          expected_unit_price_cents: 10_000,
        },
      ],
      expected_total_cents: 30_000,
      accept_changed: false,
    })
  })
})
