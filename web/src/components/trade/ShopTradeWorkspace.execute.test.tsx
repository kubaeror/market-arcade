import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import { ApiError } from '../../api/client'
import type { ShopTradeRequest, ShopTradeResult } from '../../api/types'
import {
  cardMainButton,
  hoisted,
  previewForRequest,
  renderWorkspace,
  resetShopTradeWorkspaceMocks,
  resultFor,
  selectPromoAndGive,
} from './ShopTradeWorkspace.testSupport'

describe('ShopTradeWorkspace', () => {
  beforeEach(resetShopTradeWorkspaceMocks)

  afterEach(() => {
    cleanup()
  })

  it('hides non-tradable inventory, previews promo trade, confirms, executes idempotently and invalidates', async () => {
    const user = userEvent.setup()
    const { invalidateSpy } = renderWorkspace()
    await screen.findByTestId('shop-grid')

    // Non-tradable keys are hidden with the shared B guard note.
    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable item hidden/i)
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()

    // Promo card shows effective availability, countdown and promo badge.
    const card = within(screen.getByTestId('shop-grid'))
      .getAllByTestId('shop-item-card')
      .find((entry) => entry.getAttribute('data-sku') === 'sticker-103_stack')!
    expect(card).toHaveTextContent('3 of 10 left at promo price')
    expect(card).toHaveTextContent('01:00:00')
    expect(card).toHaveTextContent('-40%')

    await selectPromoAndGive(user)
    await waitFor(() =>
      expect(screen.getByTestId('shop-offer-bar').querySelector('button')).toBeTruthy(),
    )
    await waitFor(() =>
      expect(screen.getByTestId('shop-required-topup')).toHaveTextContent('Top-up $35.01'),
    )
    expect(screen.getByTestId('shop-balance-after')).toHaveTextContent('$964.99')
    expect(screen.getByTestId('shop-promo-savings')).toHaveTextContent('Promo savings $24.00')
    expect(screen.getByTestId('shop-offer-status')).toHaveTextContent('Ready to trade')
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 3 of 3')
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 3 of 3')
    expect(screen.getByLabelText('Sticker | High quantity')).toHaveValue('3')
    expect(screen.getByLabelText('Sticker | Banana quantity')).toHaveValue('3')

    const firstPreviewBody = hoisted.shopPreview.mock.calls[0]?.[0] as ShopTradeRequest
    expect(firstPreviewBody).toMatchObject({
      give_instances: [],
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
      receive_items: [
        { sku: 'sticker-103_stack', qty: 3, expected_unit_price_cents: 1200 },
      ],
    })
    expect(firstPreviewBody.expected_give_value_cents).toBeUndefined()

    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    expect(dialog).toHaveTextContent('Give items (3)')
    expect(dialog).toHaveTextContent('Receive shop items (3)')
    expect(dialog).toHaveTextContent('Sticker | High')
    expect(dialog).toHaveTextContent('Promo savings $24.00')
    expect(dialog).toHaveTextContent('promo ends')
    expect(dialog).toHaveTextContent('Required Vault top-up')
    expect(dialog).toHaveTextContent('$35.01')
    expect(dialog).toHaveTextContent('Vault Balance after')
    expect(dialog).toHaveTextContent('$964.99')
    expect(dialog).toHaveTextContent('TradeDesk 83% FVM')
    expect(dialog).toHaveTextContent('Market Balance is never used')

    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    const [executeBody, executeKey] = hoisted.shopExecute.mock.calls[0] as [
      ShopTradeRequest,
      string,
    ]
    expect(executeBody).toMatchObject({
      give_instances: [],
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
      receive_items: [
        { sku: 'sticker-103_stack', qty: 3, expected_unit_price_cents: 1200 },
      ],
      expected_give_value_cents: 99,
      expected_receive_value_cents: 3600,
      expected_topup_cents: 3501,
    })
    expect(executeKey).toMatch(/^shop-/)

    const resultBanner = await screen.findByTestId('shop-trade-result')
    expect(resultBanner).toHaveTextContent('Shop trade complete')
    expect(resultBanner).toHaveTextContent('Received 3 items')
    expect(resultBanner).toHaveTextContent('Vault Balance after $964.99')
    expect(resultBanner).toHaveTextContent('Sticker | High')
    expect(
      await screen.findByText('Shop trade complete — received 3 items.'),
    ).toBeInTheDocument()

    // Selection resets after success.
    await waitFor(() =>
      expect(screen.getByTestId('shop-offer-status')).toHaveTextContent(
        'Add VAULT730 Shop items and tradable inventory items to start a trade.',
      ),
    )
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
    expect(
      cardMainButton(
        screen.getByTestId('trade-inventory-panel'),
        'trade-item-card',
        'sticker-34_stack',
      ),
    ).toHaveAttribute('aria-pressed', 'false')

    const invalidatedKeys = invalidateSpy.mock.calls.map((call) =>
      JSON.stringify((call[0] as { queryKey?: unknown } | undefined)?.queryKey),
    )
    expect(invalidatedKeys).toContain(JSON.stringify(['exchange', 'shop']))
    expect(invalidatedKeys).toContain(JSON.stringify(['inventory']))
    expect(invalidatedKeys).toContain(JSON.stringify(['me']))
    expect(invalidatedKeys).toContain(JSON.stringify(['vault']))
    expect(invalidatedKeys).toContain(JSON.stringify(['tape']))
  })

  it('shows no-payout and insufficient-funds blockers with execute disabled', async () => {
    const user = userEvent.setup()
    hoisted.previewImpl = async (body) => {
      const base = previewForRequest(body)
      return {
        ...base,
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
            message: 'Give-side value exceeds receive-side value; excess value is not paid out',
          },
        ],
      }
    }
    const { unmount } = renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    expect(await screen.findByTestId('shop-no-payout-warning')).toHaveTextContent(
      'never pays cash or Vault Balance',
    )
    expect(screen.getByTestId('shop-issues')).toHaveTextContent(
      'Give value exceeds receive value — no payout is made for excess give value.',
    )
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
    unmount()

    hoisted.previewImpl = async (body) => {
      const base = previewForRequest(body)
      return {
        ...base,
        valid: false,
        can_execute: false,
        sufficient_balance: false,
        shortfall_cents: 500,
        required_topup_cents: 1167,
        vault_balance_after_cents: 0,
        issues: [{ code: 'insufficient_funds', message: 'Vault Balance short' }],
      }
    }
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    expect(await screen.findByTestId('shop-insufficient-funds')).toHaveTextContent(
      'Vault Balance is $5.00 short of the $11.67 top-up. Market Balance is never used.',
    )
    expect(screen.getByTestId('shop-shortfall')).toHaveTextContent('Shortfall $5.00')
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
  })

  it('revalidates a 409 shop_trade_conflict, requires re-confirm and uses a new idempotency key', async () => {
    const user = userEvent.setup()
    let previewPhase = 0
    hoisted.previewImpl = async (body) => {
      previewPhase += 1
      const base = previewForRequest(body)
      if (previewPhase === 1) {
        return base
      }
      if (previewPhase === 2) {
        return {
          ...base,
          can_execute: false,
          receive_lines: base.receive_lines.map((line) => ({
            ...line,
            unit_price_cents: 1300,
            line_total_cents: 1300,
            promo_savings_cents: 700,
          })),
          receive_value_cents: 1300,
          promo_savings_cents: 700,
          required_topup_cents: 1267,
          vault_balance_after_cents: 98_733,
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
              expected_unit_price_cents: 1200,
              current_unit_price_cents: 1300,
              available: 0,
              reason: 'total_changed',
              message: 'total changed',
            },
          ],
        }
      }
      return {
        ...base,
        receive_lines: base.receive_lines.map((line) => ({
          ...line,
          unit_price_cents: 1300,
          line_total_cents: 1300,
          promo_savings_cents: 700,
        })),
        receive_value_cents: 1300,
        promo_savings_cents: 700,
        required_topup_cents: 1267,
        vault_balance_after_cents: 98_733,
      }
    }
    let executeCalls = 0
    hoisted.executeImpl = async (body) => {
      executeCalls += 1
      if (executeCalls === 1) {
        throw new ApiError(409, 'shop_trade_conflict', 'Shop trade quote changed', {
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
          ],
          new_total_cents: 1300,
          give_value_cents: 33,
          required_topup_cents: 1267,
        })
      }
      return resultFor(body)
    }
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))

    expect(await within(dialog).findByTestId('shop-submit-error')).toHaveTextContent(
      'Shop trade conflict',
    )
    expect(await within(dialog).findByTestId('shop-confirm-changed-lines')).toHaveTextContent(
      'price changed from $12.00 to $13.00',
    )
    const confirmButton = within(dialog).getByRole('button', { name: 'Confirm shop trade' })
    expect(confirmButton).toBeDisabled()
    const revalidate = await within(dialog).findByRole('button', {
      name: 'Accept updated prices',
    })
    await user.click(revalidate)
    await waitFor(() => expect(confirmButton).toBeEnabled())
    await user.click(confirmButton)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(2))

    const [firstBody, firstKey] = hoisted.shopExecute.mock.calls[0] as [ShopTradeRequest, string]
    const [secondBody, secondKey] = hoisted.shopExecute.mock.calls[1] as [
      ShopTradeRequest,
      string,
    ]
    expect(firstBody.expected_receive_value_cents).toBe(3600)
    expect(secondBody).toMatchObject({
      receive_items: [
        { sku: 'sticker-103_stack', qty: 3, expected_unit_price_cents: 1300 },
      ],
      expected_give_value_cents: 99,
      expected_receive_value_cents: 1300,
      expected_topup_cents: 1267,
    })
    expect(secondKey).not.toBe(firstKey)
    expect(await screen.findByTestId('shop-trade-result')).toHaveTextContent('Shop trade complete')
  })

  it('reuses the same idempotency key on retry of the same body and rotates it after key reuse errors', async () => {
    const user = userEvent.setup()
    let attempt = 0
    hoisted.executeImpl = async (body) => {
      attempt += 1
      if (attempt === 1) {
        throw new Error('Network down')
      }
      if (attempt === 2) {
        throw new ApiError(409, 'idempotency_key_reused', 'Idempotency key reused')
      }
      return resultFor(body)
    }
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    const confirm = within(dialog).getByRole('button', { name: 'Confirm shop trade' })
    await user.click(confirm)
    expect(await within(dialog).findByTestId('shop-submit-error')).toHaveTextContent('Network down')
    await user.click(confirm)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(2))
    expect(hoisted.shopExecute.mock.calls[1]?.[1]).toBe(hoisted.shopExecute.mock.calls[0]?.[1])
    expect(await within(dialog).findByTestId('shop-submit-error')).toHaveTextContent(
      'Request key reused',
    )
    await user.click(confirm)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(3))
    expect(hoisted.shopExecute.mock.calls[2]?.[1]).not.toBe(
      hoisted.shopExecute.mock.calls[0]?.[1],
    )
    expect(await screen.findByTestId('shop-trade-result')).toBeInTheDocument()
  })

  it('prevents double-submit while execute is pending', async () => {
    const user = userEvent.setup()
    let resolveExecute!: (value: ShopTradeResult) => void
    hoisted.executeImpl = (body) =>
      new Promise<ShopTradeResult>((resolve) => {
        resolveExecute = () => resolve(resultFor(body))
      })
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    const confirm = within(dialog).getByRole('button', { name: 'Confirm shop trade' })
    await user.click(confirm)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    await user.click(confirm)
    expect(hoisted.shopExecute).toHaveBeenCalledTimes(1)
    expect(confirm).toBeDisabled()
    resolveExecute(resultFor(hoisted.shopExecute.mock.calls[0]?.[0] as ShopTradeRequest))
    expect(await screen.findByTestId('shop-trade-result')).toBeInTheDocument()
  })
})
