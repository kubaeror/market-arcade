import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  CheckoutPreviewResponse,
  CheckoutResultResponse,
} from '../../api/types'
import { VaultCartProvider } from '../../context/VaultCartContext'
import { useVaultCart } from '../../context/vaultCart'
import type { VaultCartLine } from '../../lib/vaultCart'
import { ToastProvider } from '../ui/ToastProvider'
import { VaultCartDrawer } from './VaultCartDrawer'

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

vi.mock('../../hooks/queries', () => ({
  useMe: () => ({ data: { balances: { vault_cents: 100_000 } } }),
}))

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

function cartLine(overrides: Partial<VaultCartLine> = {}): VaultCartLine {
  return {
    id: 'vc_1',
    kind: 'stack',
    sku: 'sticker-34_stack',
    instanceId: null,
    qty: 2,
    name: 'Sticker | Banana',
    image: 'sticker-34.png',
    rarityColor: '#4b69ff',
    variantLine: 'Stackable',
    unitPriceCents: 37,
    stockLimit: 10,
    promoId: null,
    ...overrides,
  }
}

function previewResponse(
  overrides: Partial<CheckoutPreviewResponse> = {},
): CheckoutPreviewResponse {
  return {
    revision: 5,
    world_time_ms: 1_766_210_000_000,
    lines: [
      {
        index: 0,
        kind: 'stack',
        instance_id: null,
        sku: 'sticker-34_stack',
        qty: 2,
        unit_price_cents: 37,
        promo_id: null,
        promo_discount_bps: null,
        available: 10,
        valid: true,
        line_total_cents: 74,
        reason: null,
      },
    ],
    changed_lines: [],
    total_cents: 74,
    expected_total_cents: 74,
    total_changed: false,
    all_available: true,
    balance_cents: 100_000,
    sufficient: true,
    shortfall_cents: 0,
    item_count: 2,
    requires_confirmation: false,
    ...overrides,
  }
}

function checkoutSuccess(totalCents = 74): CheckoutResultResponse {
  return {
    revision: 6,
    world_time_ms: 1_766_210_000_100,
    purchased_instances: [],
    purchased_stacks: [
      {
        stack_id: 'stk_bought',
        sku: 'sticker-34_stack',
        qty: 2,
        unit_price_cents: Math.round(totalCents / 2),
        total_cents: totalCents,
      },
    ],
    total_cents: totalCents,
    balance_after_cents: 100_000 - totalCents,
    ledger_entry_id: 1,
    lock_until_ms: 1_766_210_000_100 + 1_800_000,
    item_count: 2,
    message: 'Purchased 2 item(s)',
  }
}

function conflictPreview(overrides: Partial<CheckoutPreviewResponse> = {}): CheckoutPreviewResponse {
  return previewResponse({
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
        available: 10,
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
        available: 10,
        reason: 'price_changed',
        message: 'Price changed to $0.40',
      },
    ],
    total_cents: 80,
    expected_total_cents: 72,
    total_changed: true,
    requires_confirmation: true,
    item_count: 2,
    ...overrides,
  })
}

function CartControls({ firstLineId }: { firstLineId: string }) {
  const cart = useVaultCart()
  return (
    <div>
      <button
        type="button"
        onClick={() => cart.updateQty(firstLineId, 3)}
      >
        external bump qty
      </button>
      <button type="button" onClick={() => cart.remove(firstLineId)}>
        external remove first line
      </button>
    </div>
  )
}

function renderDrawer(initialLines: VaultCartLine[]) {
  window.localStorage.setItem('vault730_cart_p_1', JSON.stringify(initialLines))
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <MemoryRouter>
          <VaultCartProvider profileId="p_1">
            <CartControls firstLineId={initialLines[0]?.id ?? ''} />
            <VaultCartDrawer open onClose={() => undefined} />
          </VaultCartProvider>
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('VaultCartDrawer preview freshness', () => {
  beforeEach(() => {
    window.localStorage.clear()
    previewMock.mockReset()
    checkoutMock.mockReset()
  })

  afterEach(() => {
    window.localStorage.clear()
  })

  it('blocks the old conflict confirm after a cart edit until a fresh matching preview arrives', async () => {
    previewMock.mockResolvedValueOnce(conflictPreview())
    renderDrawer([cartLine({ unitPriceCents: 36 })])

    const reviewButton = await screen.findByRole('button', { name: 'Review changes' })
    await waitFor(() => expect(reviewButton).toBeEnabled())
    fireEvent.click(reviewButton)

    const staleConfirm = await screen.findByRole('button', { name: /Confirm new total · \$0\.80/ })
    expect(staleConfirm).toBeEnabled()

    const freshPreview = deferred<CheckoutPreviewResponse>()
    previewMock.mockReturnValueOnce(freshPreview.promise)

    // Edit the cart while the stale conflict dialog is open.
    fireEvent.click(screen.getByRole('button', { name: 'external bump qty' }))

    // The stale dialog must disappear/disable immediately and the button shows revalidation.
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: /Confirm new total/ })).not.toBeInTheDocument(),
    )
    const loadingButton = screen.getByRole('button', { name: /Revalidating/ })
    expect(loadingButton).toBeDisabled()
    expect(previewMock).toHaveBeenCalledTimes(2)
    expect(checkoutMock).not.toHaveBeenCalled()

    await act(async () => {
      freshPreview.resolve(
        conflictPreview({
          lines: [
            {
              index: 0,
              kind: 'stack',
              instance_id: null,
              sku: 'sticker-34_stack',
              qty: 3,
              unit_price_cents: 40,
              promo_id: null,
              promo_discount_bps: null,
              available: 10,
              valid: true,
              line_total_cents: 120,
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
              available: 10,
              reason: 'price_changed',
              message: 'Price changed to $0.40',
            },
          ],
          total_cents: 120,
          expected_total_cents: 108,
          item_count: 3,
        }),
      )
    })

    const freshReview = await screen.findByRole('button', { name: 'Review changes' })
    await waitFor(() => expect(freshReview).toBeEnabled())
    fireEvent.click(freshReview)

    const freshConfirm = await screen.findByRole('button', { name: /Confirm new total · \$1\.20/ })
    expect(freshConfirm).toBeEnabled()
    expect(screen.queryByRole('button', { name: /Confirm new total · \$0\.80/ })).not.toBeInTheDocument()

    checkoutMock.mockResolvedValueOnce(checkoutSuccess(120))
    fireEvent.click(freshConfirm)
    await waitFor(() => expect(checkoutMock).toHaveBeenCalledTimes(1))
    expect(checkoutMock).toHaveBeenCalledWith({
      items: [{ sku: 'sticker-34_stack', qty: 3, expected_unit_price_cents: 36 }],
      expected_total_cents: 120,
      accept_changed: true,
    })
    expect(await screen.findByTestId('checkout-success')).toBeInTheDocument()
  })

  it('does not mis-map remaining line prices when another line is removed with an old preview', async () => {
    const stack = cartLine({ id: 'vc_stack', sku: 'sticker-a_stack', qty: 1, unitPriceCents: 10 })
    const instance = cartLine({
      id: 'vc_inst',
      kind: 'instance',
      sku: 'skin-ak-redline_ft_normal',
      instanceId: 'inst_b',
      qty: 1,
      unitPriceCents: 2_500,
    })
    previewMock.mockResolvedValueOnce(
      previewResponse({
        lines: [
          {
            index: 0,
            kind: 'stack',
            instance_id: null,
            sku: 'sticker-a_stack',
            qty: 1,
            unit_price_cents: 10,
            promo_id: null,
            promo_discount_bps: null,
            available: 5,
            valid: true,
            line_total_cents: 10,
            reason: null,
          },
          {
            index: 1,
            kind: 'instance',
            instance_id: 'inst_b',
            sku: 'skin-ak-redline_ft_normal',
            qty: 1,
            unit_price_cents: 2_500,
            promo_id: null,
            promo_discount_bps: null,
            available: 1,
            valid: true,
            line_total_cents: 2_500,
            reason: null,
          },
        ],
        total_cents: 2_510,
        expected_total_cents: 2_510,
        item_count: 2,
      }),
    )
    renderDrawer([stack, instance])

    await screen.findByRole('button', { name: /Checkout · \$25\.10/ })
    expect(screen.getAllByTestId('vault-cart-line')).toHaveLength(2)

    const nextPreview = deferred<CheckoutPreviewResponse>()
    previewMock.mockReturnValueOnce(nextPreview.promise)
    // Remove the first (stack) line while the two-line preview is on screen.
    fireEvent.click(screen.getByRole('button', { name: 'external remove first line' }))

    await waitFor(() => expect(screen.getAllByTestId('vault-cart-line')).toHaveLength(1))
    const remainingLine = screen.getByTestId('vault-cart-line')
    // The remaining instance line must show its own price, never the removed line's $0.10.
    expect(remainingLine).toHaveTextContent('$25.00')
    expect(remainingLine).not.toHaveTextContent('$0.10')
    expect(screen.getByRole('button', { name: /Revalidating/ })).toBeDisabled()

    await act(async () => {
      nextPreview.resolve(
        previewResponse({
          lines: [
            {
              index: 0,
              kind: 'instance',
              instance_id: 'inst_b',
              sku: 'skin-ak-redline_ft_normal',
              qty: 1,
              unit_price_cents: 2_600,
              promo_id: null,
              promo_discount_bps: null,
              available: 1,
              valid: true,
              line_total_cents: 2_600,
              reason: null,
            },
          ],
          total_cents: 2_600,
          expected_total_cents: 2_600,
          item_count: 1,
        }),
      )
    })
    await waitFor(() => expect(screen.getByTestId('vault-cart-line')).toHaveTextContent('$26.00'))
  })

  it('still executes a clean cart checkout with a fresh preview', async () => {
    previewMock.mockResolvedValueOnce(previewResponse())
    checkoutMock.mockResolvedValueOnce(checkoutSuccess())
    renderDrawer([cartLine()])

    const checkoutButton = await screen.findByRole('button', { name: /Checkout · \$0\.74/ })
    await waitFor(() => expect(checkoutButton).toBeEnabled())
    fireEvent.click(checkoutButton)

    await waitFor(() => expect(checkoutMock).toHaveBeenCalledTimes(1))
    expect(checkoutMock).toHaveBeenCalledWith({
      items: [{ sku: 'sticker-34_stack', qty: 2, expected_unit_price_cents: 37 }],
      expected_total_cents: 74,
      accept_changed: false,
    })
    expect(await screen.findByTestId('checkout-success')).toBeInTheDocument()
  })

  it('shows effective promo stock from the checkout preview and sold-out state', async () => {
    const line = cartLine({ qty: 1, unitPriceCents: 24, promoId: 'promo_1', stockLimit: 3 })
    previewMock.mockResolvedValueOnce(
      previewResponse({
        lines: [
          {
            index: 0,
            kind: 'stack',
            instance_id: null,
            sku: 'sticker-34_stack',
            qty: 1,
            unit_price_cents: 24,
            promo_id: 'promo_1',
            promo_discount_bps: 2_500,
            promo_available_units: 2,
            promo_qty_limit: 10,
            available: 2,
            valid: true,
            line_total_cents: 24,
            reason: null,
          },
        ],
        total_cents: 24,
        expected_total_cents: 24,
        item_count: 1,
      }),
    )
    const { unmount } = render(
      (() => {
        window.localStorage.setItem('vault730_cart_p_1', JSON.stringify([line]))
        const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
        return (
          <QueryClientProvider client={queryClient}>
            <ToastProvider>
              <MemoryRouter>
                <VaultCartProvider profileId="p_1">
                  <VaultCartDrawer open onClose={() => undefined} />
                </VaultCartProvider>
              </MemoryRouter>
            </ToastProvider>
          </QueryClientProvider>
        )
      })(),
    )
    const row = await screen.findByTestId('vault-cart-line')
    expect(await within(row).findByText('2 of 10 left at promo price')).toBeInTheDocument()
    expect(within(row).getByTitle(/2 of 10 left at promo price — \$0\.24 each/)).toBeInTheDocument()
    unmount()

    previewMock.mockResolvedValueOnce(
      previewResponse({
        lines: [
          {
            index: 0,
            kind: 'stack',
            instance_id: null,
            sku: 'sticker-34_stack',
            qty: 1,
            unit_price_cents: 24,
            promo_id: 'promo_1',
            promo_discount_bps: 2_500,
            promo_available_units: 0,
            promo_qty_limit: 10,
            available: 0,
            valid: false,
            line_total_cents: 24,
            reason: 'out_of_stock',
          },
        ],
        total_cents: 24,
        expected_total_cents: 24,
        all_available: false,
        item_count: 1,
      }),
    )
    window.localStorage.setItem('vault730_cart_p_2', JSON.stringify([line]))
    const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <MemoryRouter>
            <VaultCartProvider profileId="p_2">
              <VaultCartDrawer open onClose={() => undefined} />
            </VaultCartProvider>
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(await screen.findByText('Promo sold out')).toBeInTheDocument()
  })

  it('shows SKU-level promo availability for an unavailable unique instance line', async () => {
    const line = cartLine({
      id: 'vc_instance',
      kind: 'instance',
      instanceId: 'inst_house_1',
      qty: 1,
      unitPriceCents: 12_000,
      promoId: 'promo_1',
      stockLimit: 1,
    })
    window.localStorage.setItem('vault730_cart_p_3', JSON.stringify([line]))
    previewMock.mockResolvedValueOnce(
      previewResponse({
        lines: [
          {
            index: 0,
            kind: 'instance',
            instance_id: 'inst_house_1',
            sku: 'skin-x_fn_normal',
            qty: 1,
            unit_price_cents: 12_000,
            promo_id: 'promo_1',
            promo_discount_bps: 2_500,
            promo_available_units: 2,
            promo_qty_limit: 10,
            available: 0,
            valid: false,
            line_total_cents: 12_000,
            reason: 'instance_unavailable',
          },
        ],
        total_cents: 12_000,
        expected_total_cents: 12_000,
        all_available: false,
        item_count: 1,
      }),
    )
    const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <MemoryRouter>
            <VaultCartProvider profileId="p_3">
              <VaultCartDrawer open onClose={() => undefined} />
            </VaultCartProvider>
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    const row = await screen.findByTestId('vault-cart-line')
    expect(await within(row).findByText('2 of 10 left at promo price')).toBeInTheDocument()
    expect(within(row).getByText(/Unavailable/)).toBeInTheDocument()
    expect(within(row).queryByText('Promo sold out')).not.toBeInTheDocument()
  })

  it('treats bulk cart lines like stack quantity lines with promo fallback and sku+qty checkout', async () => {
    const bulkLine = cartLine({
      id: 'vc_bulk',
      kind: 'bulk',
      sku: 'knife-vanilla_fn_normal',
      name: '★ Knife',
      variantLine: 'Bulk',
      qty: 3,
      unitPriceCents: 10_000,
      stockLimit: 5,
      promoId: 'promo_1',
    })
    previewMock.mockResolvedValueOnce(
      previewResponse({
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
            available: 4,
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
    checkoutMock.mockResolvedValueOnce({
      ...checkoutSuccess(30_000),
      purchased_instances: ['inst_new_1', 'inst_new_2', 'inst_new_3'],
      purchased_stacks: [],
      item_count: 3,
    })
    renderDrawer([bulkLine])

    const row = await screen.findByTestId('vault-cart-line')
    expect(await within(row).findByText('4 of 10 left at promo price')).toBeInTheDocument()
    expect(within(row).getByLabelText('Quantity for ★ Knife')).toHaveValue('3')
    expect(within(row).getByText('Promo applied')).toBeInTheDocument()

    const checkoutButton = await screen.findByRole('button', { name: /Checkout · \$300\.00/ })
    await waitFor(() => expect(checkoutButton).toBeEnabled())
    fireEvent.click(checkoutButton)
    await waitFor(() => expect(checkoutMock).toHaveBeenCalledTimes(1))
    expect(checkoutMock).toHaveBeenCalledWith({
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
    expect(await screen.findByTestId('checkout-success')).toBeInTheDocument()
  })
})
