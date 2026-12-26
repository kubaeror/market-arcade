import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '../../api/client'
import type { CheckoutPreviewResponse } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { VaultBuyNowModal, type BuyNowTarget } from './VaultBuyNowModal'

const { previewMock, checkoutMock } = vi.hoisted(() => ({
  previewMock: vi.fn(),
  checkoutMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  vaultApi: {
    checkoutPreview: previewMock,
    checkout: checkoutMock,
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
    checkoutMock.mockReset()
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
            message: 'Price for Sticker | Banana changed to $0.50',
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
    expect(screen.queryByText(/cents/i)).not.toBeInTheDocument()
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

describe('VaultBuyNowModal multi-line offers', () => {
  const offerLines = [
    {
      sku: 'skin-x_fn_normal',
      instanceId: 'inst_a',
      qty: 1,
      unitPriceCents: 150,
      variantLine: 'FN · float 0.0111',
    },
    {
      sku: 'skin-x_fn_normal',
      instanceId: 'inst_b',
      qty: 1,
      unitPriceCents: 200,
      variantLine: 'FN · float 0.0222',
    },
    {
      sku: 'skin-x_fn_normal',
      instanceId: 'inst_c',
      qty: 1,
      unitPriceCents: 250,
      variantLine: 'FN · float 0.0333',
    },
  ]
  const expectedItems = [
    { instance_id: 'inst_a', qty: 1, expected_unit_price_cents: 150 },
    { instance_id: 'inst_b', qty: 1, expected_unit_price_cents: 200 },
    { instance_id: 'inst_c', qty: 1, expected_unit_price_cents: 250 },
  ]

  function multiPreview(overrides: Partial<CheckoutPreviewResponse> = {}) {
    return preview({
      lines: offerLines.map((line, index) => ({
        index,
        kind: 'instance',
        instance_id: line.instanceId,
        sku: line.sku,
        qty: 1,
        unit_price_cents: line.unitPriceCents,
        promo_id: null,
        promo_discount_bps: null,
        promo_available_units: null,
        promo_qty_limit: null,
        available: 1,
        valid: true,
        line_total_cents: line.unitPriceCents,
        reason: null,
      })),
      total_cents: 600,
      expected_total_cents: 600,
      item_count: 3,
      ...overrides,
    })
  }

  function renderMulti() {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    return render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <VaultBuyNowModal
              open
              target={{
                sku: 'skin-x_fn_normal',
                qty: 3,
                unitPriceCents: 200,
                name: 'AK-47 | Test Skin',
                variantLine: 'FN',
                lines: offerLines,
              }}
              onClose={() => undefined}
            />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
  }

  it('previews the exact instance ids and executes one atomic checkout with the summed total', async () => {
    previewMock.mockResolvedValue(multiPreview())
    checkoutMock.mockResolvedValue({
      revision: 6,
      world_time_ms: 1_766_210_000_000,
      purchased_instances: ['inst_a', 'inst_b', 'inst_c'],
      purchased_stacks: [],
      total_cents: 600,
      balance_after_cents: 99_400,
      ledger_entry_id: 1,
      lock_until_ms: 0,
      item_count: 3,
      message: 'Purchased 3 offers for $6.00.',
    })
    renderMulti()
    expect(await screen.findByText('3 offers selected')).toBeInTheDocument()
    expect(screen.getAllByText('$6.00').length).toBeGreaterThan(0)
    expect(screen.getByTestId('buy-now-multi-lines')).toHaveTextContent('float 0.0111')
    expect(previewMock).toHaveBeenCalledWith({
      items: expectedItems,
      expected_total_cents: 600,
      accept_changed: false,
    })
    expect(screen.queryByText(/inst_a|skin-x_fn_normal/)).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm purchase · $6.00' }))
    await waitFor(() => {
      expect(checkoutMock).toHaveBeenCalledTimes(1)
    })
    expect(checkoutMock).toHaveBeenCalledWith({
      items: expectedItems,
      expected_total_cents: 600,
      accept_changed: false,
    })
  })

  it('confirms changed multi-line totals with accept_changed and keeps every selected id', async () => {
    previewMock.mockResolvedValue(
      multiPreview({
        lines: offerLines.map((line, index) => ({
          index,
          kind: 'instance',
          instance_id: line.instanceId,
          sku: line.sku,
          qty: 1,
          unit_price_cents: index === 2 ? 260 : line.unitPriceCents,
          promo_id: null,
          promo_discount_bps: null,
          promo_available_units: null,
          promo_qty_limit: null,
          available: 1,
          valid: true,
          line_total_cents: index === 2 ? 260 : line.unitPriceCents,
          reason: null,
        })),
        changed_lines: [
          {
            index: 2,
            sku: 'skin-x_fn_normal',
            display_name: 'AK-47 | Test Skin',
            instance_id: 'inst_c',
            expected_unit_price_cents: 250,
            current_unit_price_cents: 260,
            available: 1,
            reason: 'price_changed',
            message: 'Price changed',
          },
        ],
        total_cents: 610,
        expected_total_cents: 600,
        total_changed: true,
        requires_confirmation: true,
      }),
    )
    checkoutMock.mockResolvedValue({
      revision: 6,
      world_time_ms: 1_766_210_000_000,
      purchased_instances: ['inst_a', 'inst_b', 'inst_c'],
      purchased_stacks: [],
      total_cents: 610,
      balance_after_cents: 99_390,
      ledger_entry_id: 1,
      lock_until_ms: 0,
      item_count: 3,
      message: 'Purchased 3 offers for $6.10.',
    })
    renderMulti()
    expect(await screen.findByText(/Price or stock changed/)).toBeInTheDocument()
    expect(screen.getAllByText(/AK-47 \| Test Skin/).length).toBeGreaterThan(0)
    fireEvent.click(screen.getByRole('button', { name: 'Confirm new total · $6.10' }))
    await waitFor(() => {
      expect(checkoutMock).toHaveBeenCalledTimes(1)
    })
    expect(checkoutMock).toHaveBeenCalledWith({
      items: expectedItems,
      expected_total_cents: 610,
      accept_changed: true,
    })
  })

  it('forwards selected offer ids/generation and refreshes after a stale-offer 409', async () => {
    const offerLinesWithIds = offerLines.map((line, index) => ({
      ...line,
      offerId: 299 + index,
      expectedGeneration: 12,
    }))
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    previewMock.mockResolvedValue(multiPreview())
    checkoutMock.mockRejectedValueOnce(
      new ApiError(409, 'vault_offer_stale', 'vault offer is stale: generation_mismatch', {
        offer_id: 299,
        reason: 'generation_mismatch',
      }),
    )
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <VaultBuyNowModal
              open
              target={{
                sku: 'skin-x_fn_normal',
                qty: 3,
                unitPriceCents: 200,
                name: 'AK-47 | Test Skin',
                variantLine: 'FN',
                lines: offerLinesWithIds,
              }}
              onClose={() => undefined}
            />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(await screen.findByText('3 offers selected')).toBeInTheDocument()
    expect(previewMock).toHaveBeenCalledWith({
      items: [
        { instance_id: 'inst_a', qty: 1, expected_unit_price_cents: 150, offer_id: 299, expected_generation: 12 },
        { instance_id: 'inst_b', qty: 1, expected_unit_price_cents: 200, offer_id: 300, expected_generation: 12 },
        { instance_id: 'inst_c', qty: 1, expected_unit_price_cents: 250, offer_id: 301, expected_generation: 12 },
      ],
      expected_total_cents: 600,
      accept_changed: false,
    })
    fireEvent.click(screen.getByRole('button', { name: 'Confirm purchase · $6.00' }))
    expect(await screen.findByTestId('vault-offer-stale')).toHaveTextContent(
      /Offer expired or changed/,
    )
    await waitFor(() => {
      expect(previewMock).toHaveBeenCalledTimes(2)
    })
  })

  it('revalidates the same multi-line request after a checkout failure', async () => {
    previewMock.mockResolvedValue(multiPreview())
    checkoutMock.mockRejectedValue(new Error('quote_expired'))
    renderMulti()
    expect(await screen.findByText('3 offers selected')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Confirm purchase · $6.00' }))
    await waitFor(() => {
      expect(previewMock).toHaveBeenCalledTimes(2)
    })
    expect(previewMock).toHaveBeenNthCalledWith(1, {
      items: expectedItems,
      expected_total_cents: 600,
      accept_changed: false,
    })
    expect(previewMock).toHaveBeenNthCalledWith(2, {
      items: expectedItems,
      expected_total_cents: 600,
      accept_changed: false,
    })
    expect(screen.getByText(/3 offers selected/)).toBeInTheDocument()
  })
})
