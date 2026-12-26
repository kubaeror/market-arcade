import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { ShopTradePreview } from '../../api/types'
import { ShopOfferBar, type ShopOfferBarProps } from './ShopOfferBar'

const preview = (overrides: Partial<ShopTradePreview> = {}): ShopTradePreview => ({
  revision: 1,
  world_time_ms: 1_000_000,
  valid: true,
  can_execute: true,
  all_available: true,
  sufficient_balance: true,
  give_lines: [
    {
      index: 0,
      kind: 'stack',
      instance_id: null,
      sku: 'sticker-34_stack',
      qty: 1,
      unit_fvm_cents: 40,
      unit_value_cents: 33,
      line_value_cents: 33,
      promo_purchase: false,
      promo_guard_cap_cents: null,
    },
  ],
  receive_lines: [
    {
      index: 0,
      kind: 'stack',
      instance_id: null,
      sku: 'sticker-103_stack',
      qty: 2,
      valid: true,
      reason: null,
      available: 3,
      stock_units: 5,
      normal_unit_price_cents: 2000,
      unit_price_cents: 1200,
      promo_savings_cents: 1600,
      line_total_cents: 2400,
      promo: null,
      promo_id: 'promo_1',
      promo_discount_bps: 4000,
      promo_end_at_ms: 4_600_000,
      promo_remaining_qty: 3,
      promo_qty_limit: 10,
      promo_available_units: 3,
    },
  ],
  changed_lines: [],
  issues: [],
  give_value_cents: 33,
  receive_value_cents: 2400,
  promo_savings_cents: 1600,
  required_topup_cents: 2367,
  excess_give_value_cents: 0,
  give_exceeds_receive: false,
  wallet_vault_cents: 100_000,
  vault_balance_after_cents: 97_633,
  shortfall_cents: 0,
  give_item_count: 1,
  receive_item_count: 2,
  ...overrides,
})

function renderBar(overrides: Partial<ShopOfferBarProps> = {}) {
  const props: ShopOfferBarProps = {
    vaultBalanceCents: 100_000,
    hasTerms: true,
    hasGive: true,
    hasReceive: true,
    giveCount: 1,
    receiveCount: 2,
    preview: preview(),
    previewLoading: false,
    previewError: null,
    onRetryPreview: vi.fn(),
    onRevalidate: vi.fn(),
    onClear: vi.fn(),
    canSubmit: true,
    isPending: false,
    onSubmit: vi.fn(),
    worldTimeMs: 1_000_000,
    nameForSku: (sku: string) =>
      sku === 'sticker-34_stack'
        ? 'Sticker | Banana'
        : sku === 'sticker-103_stack'
          ? 'Sticker | High'
          : undefined,
    ...overrides,
  }
  return { ...render(<ShopOfferBar {...props} />), props }
}

describe('ShopOfferBar', () => {
  it('shows sticky totals, promo savings, top-up and Vault Balance after', () => {
    renderBar()
    const bar = screen.getByTestId('shop-offer-bar')
    expect(bar.className).toContain('top-[var(--shell-sticky-top)]')
    expect(bar.querySelector('.mx-auto')?.className).toContain('max-w-5xl')
    expect(bar.querySelector('.justify-center')).toBeTruthy()
    expect(screen.getByTestId('shop-offer-status').className).toContain('justify-center')
    expect(screen.getByTestId('shop-your-offer')).toHaveTextContent('$0.33')
    expect(screen.getByTestId('shop-you-receive')).toHaveTextContent('$24.00')
    expect(screen.getByTestId('shop-balance-after')).toHaveTextContent('$976.33')
    expect(screen.getByTestId('shop-required-topup')).toHaveTextContent('Top-up $23.67')
    expect(screen.getByTestId('shop-promo-savings')).toHaveTextContent('Promo savings $16.00')
    expect(screen.getByTestId('shop-offer-status')).toHaveTextContent('Ready to trade')
    expect(screen.getByTestId('shop-offer-status')).toHaveTextContent('Market Balance is never used.')
    expect(screen.getByTestId('shop-give-total')).toHaveTextContent('Give $0.33')
    expect(screen.getByTestId('shop-receive-total')).toHaveTextContent('Receive $24.00')
    expect(screen.getByTestId('shop-preview-receive-line')).toHaveTextContent('promo save $16.00')
    expect(screen.getByTestId('shop-preview-receive-line')).toHaveTextContent('promo ends')
    expect(screen.getByTestId('shop-give-lines')).toHaveTextContent('Sticker | Banana')
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })

  it('shows explicit no-payout warning and disables submit when give exceeds receive', () => {
    renderBar({
      preview: preview({
        valid: false,
        can_execute: false,
        give_exceeds_receive: true,
        give_value_cents: 5000,
        receive_value_cents: 1200,
        excess_give_value_cents: 3800,
        required_topup_cents: 0,
        issues: [
          {
            code: 'insufficient_shop_value',
            message: 'Give-side value exceeds receive-side value',
          },
        ],
      }),
      canSubmit: false,
    })
    expect(screen.getByTestId('shop-no-payout-warning')).toHaveTextContent('No payout')
    expect(screen.getByTestId('shop-no-payout-warning')).toHaveTextContent(
      'never pays cash or Vault Balance',
    )
    expect(screen.getByTestId('shop-issues')).toHaveTextContent(
      'Give value exceeds receive value — no payout is made for excess give value.',
    )
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    expect(submit).toBeDisabled()
    expect(submit).toHaveAttribute('aria-describedby', 'shop-offer-status')
  })

  it('shows insufficient Vault Balance shortfall and unavailable warnings', () => {
    renderBar({
      preview: preview({
        valid: false,
        can_execute: false,
        sufficient_balance: false,
        shortfall_cents: 500,
        required_topup_cents: 2367,
        all_available: false,
        receive_lines: [
          {
            ...preview().receive_lines[0]!,
            valid: false,
            reason: 'out_of_stock',
            available: 0,
          },
        ],
        issues: [
          { code: 'insufficient_funds', message: 'Vault Balance short' },
          { code: 'out_of_stock', message: 'out of stock', sku: 'sticker-103_stack' },
        ],
      }),
      canSubmit: false,
    })
    expect(screen.getByTestId('shop-insufficient-funds')).toHaveTextContent(
      'Vault Balance is $5.00 short of the $23.67 top-up. Market Balance is never used.',
    )
    expect(screen.getByTestId('shop-shortfall')).toHaveTextContent('Shortfall $5.00')
    expect(screen.getByTestId('shop-unavailable-warning')).toBeInTheDocument()
    expect(screen.getByTestId('shop-preview-receive-line')).toHaveTextContent('Out of stock')
    expect(screen.getByTestId('shop-issues')).toHaveTextContent('Sticker | High is out of stock.')
    expect(screen.queryByText(/Sticker #103/)).not.toBeInTheDocument()
  })

  it('renders shop trade conflicts from structured changes without raw issue messages', () => {
    renderBar({
      preview: preview({
        can_execute: false,
        changed_lines: [
          {
            index: 0,
            sku: 'sticker-103_stack',
            display_name: 'Sticker | High',
            instance_id: null,
            expected_unit_price_cents: 1200,
            current_unit_price_cents: 1300,
            available: 3,
            reason: 'price_changed',
            message: 'Price for sticker-103_stack changed to 1300 cents',
          },
        ],
        issues: [
          {
            code: 'shop_trade_conflict',
            message: 'Price for sticker-103_stack changed to 1300 cents',
          },
        ],
      }),
      canSubmit: false,
    })
    const changed = screen.getByTestId('shop-changed-lines')
    expect(changed).toHaveTextContent('Sticker | High: price changed from $12.00 to $13.00')
    const issues = screen.getByTestId('shop-issues')
    expect(issues).toHaveTextContent(
      'Prices, totals, promo or stock changed. Review the updated quote before confirming.',
    )
    expect(issues).not.toHaveTextContent('sticker-103_stack')
    expect(issues).not.toHaveTextContent('1300 cents')
  })

  it('lists changed lines with accessible text and revalidates prices', async () => {
    const user = userEvent.setup()
    const onRevalidate = vi.fn()
    renderBar({
      preview: preview({
        can_execute: false,
        changed_lines: [
          {
            index: 0,
            sku: 'sticker-103_stack',
            instance_id: null,
            expected_unit_price_cents: 1200,
            current_unit_price_cents: 1300,
            available: 3,
            reason: 'price_changed',
            message: 'price changed',
          },
          {
            index: 1,
            sku: 'total',
            instance_id: null,
            expected_unit_price_cents: 2400,
            current_unit_price_cents: 2600,
            available: 0,
            reason: 'total_changed',
            message: 'total changed',
          },
        ],
      }),
      canSubmit: false,
      onRevalidate,
    })
    const changed = screen.getByTestId('shop-changed-lines')
    expect(changed).toHaveAttribute('role', 'alert')
    expect(changed).toHaveTextContent('price changed from $12.00 to $13.00')
    expect(changed).toHaveTextContent('Shop total changed from $24.00 to $26.00')
    await user.click(within(changed).getByRole('button', { name: 'Accept updated prices' }))
    expect(onRevalidate).toHaveBeenCalledTimes(1)
  })

  it('renders bulk floatless preview lines with quantity and data-kind', () => {
    renderBar({
      preview: preview({
        receive_lines: [
          {
            index: 0,
            kind: 'bulk',
            instance_id: null,
            sku: 'knife-vanilla_fn_normal',
            qty: 3,
            valid: true,
            reason: null,
            available: 4,
            stock_units: 4,
            normal_unit_price_cents: 12_000,
            unit_price_cents: 10_000,
            promo_savings_cents: 0,
            line_total_cents: 30_000,
            promo: null,
            promo_id: null,
            promo_discount_bps: null,
            promo_end_at_ms: null,
            promo_remaining_qty: null,
            promo_qty_limit: null,
            promo_available_units: null,
          },
        ],
        receive_value_cents: 30_000,
        receive_item_count: 3,
        required_topup_cents: 29_967,
        vault_balance_after_cents: 70_033,
      }),
      receiveCount: 3,
    })
    const line = screen.getByTestId('shop-preview-receive-line')
    expect(line).toHaveAttribute('data-kind', 'bulk')
    expect(line).toHaveTextContent('×3')
    expect(line).toHaveTextContent('$300.00')
    expect(screen.getByTestId('shop-you-receive')).toHaveTextContent('$300.00')
  })

  it('shows empty guidance, loading, preview error retry and clear action', async () => {
    const user = userEvent.setup()
    const onRetryPreview = vi.fn()
    const onClear = vi.fn()
    const { rerender } = render(
      <ShopOfferBar
        vaultBalanceCents={100_000}
        hasTerms={false}
        hasGive={false}
        hasReceive={false}
        giveCount={0}
        receiveCount={0}
        preview={null}
        previewLoading={false}
        previewError={null}
        onRetryPreview={onRetryPreview}
        onRevalidate={vi.fn()}
        onClear={onClear}
        canSubmit={false}
        isPending={false}
        onSubmit={vi.fn()}
        worldTimeMs={1_000_000}
      />,
    )
    expect(screen.getByTestId('shop-offer-status')).toHaveTextContent(
      'Add VAULT730 Shop items and tradable inventory items to start a trade.',
    )
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()

    rerender(
      <ShopOfferBar
        vaultBalanceCents={100_000}
        hasTerms
        hasGive
        hasReceive={false}
        giveCount={1}
        receiveCount={0}
        preview={null}
        previewLoading={false}
        previewError={null}
        onRetryPreview={onRetryPreview}
        onRevalidate={vi.fn()}
        onClear={onClear}
        canSubmit={false}
        isPending={false}
        onSubmit={vi.fn()}
        worldTimeMs={1_000_000}
      />,
    )
    expect(screen.getByTestId('shop-offer-status')).toHaveTextContent(
      'Add at least one VAULT730 Shop item to receive.',
    )

    rerender(
      <ShopOfferBar
        vaultBalanceCents={100_000}
        hasTerms
        hasGive
        hasReceive
        giveCount={1}
        receiveCount={1}
        preview={null}
        previewLoading={false}
        previewError={new Error('Preview unavailable')}
        onRetryPreview={onRetryPreview}
        onRevalidate={vi.fn()}
        onClear={onClear}
        canSubmit={false}
        isPending={false}
        onSubmit={vi.fn()}
        worldTimeMs={1_000_000}
      />,
    )
    expect(screen.getByText('Preview unavailable')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Retry' }))
    expect(onRetryPreview).toHaveBeenCalledTimes(1)
    await user.click(screen.getByTestId('shop-clear'))
    expect(onClear).toHaveBeenCalledTimes(1)
  })
})
