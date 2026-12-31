import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import type { ShopTradeRequest } from '../../api/types'
import {
  cardMainButton,
  floatlessItem,
  giveStack,
  hoisted,
  promoItem,
  renderWorkspace,
  resetShopTradeWorkspaceMocks,
  selectPromoAndGive,
  uniqueItem,
} from './ShopTradeWorkspace.testSupport'

describe('ShopTradeWorkspace', () => {
  beforeEach(resetShopTradeWorkspaceMocks)

  afterEach(() => {
    cleanup()
  })

  it('selects a concrete unique instance from the vault detail picker and passes instance_id + price', async () => {
    const user = userEvent.setup()
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await user.click(
      within(screen.getByTestId('shop-grid')).getByRole('button', {
        name: /Choose instance — AK-47 \| Redline/,
      }),
    )
    const picker = await screen.findByRole('dialog', {
      name: /Choose instance — AK-47 \| Redline/,
    })
    await waitFor(() => expect(hoisted.vaultDetail).toHaveBeenCalledWith(uniqueItem.sku))
    const rows = within(picker).getAllByTestId('shop-instance-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('0.0673')
    expect(rows[0]).toHaveTextContent('Blue Gem')
    expect(rows[0]).toHaveTextContent('$564.00')
    await user.click(
      within(picker).getByRole('button', {
        name: 'Select AK-47 | Redline instance #house1',
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: /Choose instance/ })).not.toBeInTheDocument(),
    )
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('Instance FN · 0.0673')
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('$564.00 selected')

    await user.click(
      cardMainButton(
        screen.getByTestId('trade-inventory-panel'),
        'trade-item-card',
        'sticker-34_stack',
      ),
    )
    await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled(), { timeout: 2000 })
    const previewBody = hoisted.shopPreview.mock.calls[0]?.[0] as ShopTradeRequest
    expect(previewBody.receive_items).toEqual([
      { instance_id: 'inst_house_1', qty: 1, expected_unit_price_cents: 56_400 },
    ])

    // Reopen picker and remove the selected instance.
    await user.click(
      within(screen.getByTestId('shop-grid')).getByRole('button', {
        name: /Change instance — AK-47 \| Redline/,
      }),
    )
    const reopen = await screen.findByRole('dialog', { name: /Choose instance/ })
    await user.click(within(reopen).getByRole('button', { name: 'Remove from trade' }))
    await waitFor(() =>
      expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent(
        'Choose a concrete house instance',
      ),
    )
  })

  it('reduces selected stack quantities and sends the UI qty in Shop preview and execute', async () => {
    const user = userEvent.setup()
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled())
    await waitFor(() => expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 3 of 3'))

    await user.click(screen.getByRole('button', { name: /Decrease sticker \| high quantity/i }))
    await waitFor(() => {
      const calls = hoisted.shopPreview.mock.calls
      const last = calls[calls.length - 1]?.[0] as ShopTradeRequest
      expect(last.receive_items).toEqual([
        { sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1200 },
      ])
      expect(last.give_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 3 }])
    })
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 2 of 3')

    await user.click(screen.getByRole('button', { name: /Decrease sticker \| banana quantity/i }))
    await waitFor(() => {
      const calls = hoisted.shopPreview.mock.calls
      const last = calls[calls.length - 1]?.[0] as ShopTradeRequest
      expect(last.give_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 2 }])
      expect(last.receive_items).toEqual([
        { sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1200 },
      ])
    })
    await waitFor(() =>
      expect(screen.getByTestId('shop-required-topup')).toHaveTextContent('Top-up $23.34'),
    )

    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    const [body] = hoisted.shopExecute.mock.calls[0] as [ShopTradeRequest, string]
    expect(body).toMatchObject({
      give_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
      receive_items: [{ sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1200 }],
      expected_give_value_cents: 66,
      expected_receive_value_cents: 2400,
      expected_topup_cents: 2334,
    })
  })

  it('treats floatless bulk shop items as quantity steppers and renders bulk preview/result ids', async () => {
    const user = userEvent.setup()
    hoisted.catalog = [promoItem, uniqueItem, floatlessItem]
    hoisted.inventory = [giveStack]
    renderWorkspace()
    await screen.findByTestId('shop-grid')

    const grid = screen.getByTestId('shop-grid')
    const floatlessCard = within(grid)
      .getAllByTestId('shop-item-card')
      .find((entry) => entry.getAttribute('data-sku') === floatlessItem.sku)!
    expect(floatlessCard).toHaveTextContent('Bulk')
    expect(floatlessCard).not.toHaveTextContent('0.0000')

    await user.click(cardMainButton(grid, 'shop-item-card', floatlessItem.sku))
    expect(
      screen.queryByRole('dialog', { name: /Choose instance/ }),
    ).not.toBeInTheDocument()
    expect(hoisted.vaultDetail).not.toHaveBeenCalled()
    expect(within(floatlessCard).getByTestId('shop-selected-qty')).toHaveTextContent(
      'Selected 4 of 4',
    )
    expect(within(floatlessCard).getByLabelText('★ Knife quantity')).toHaveValue('4')

    await user.click(
      cardMainButton(
        screen.getByTestId('trade-inventory-panel'),
        'trade-item-card',
        'sticker-34_stack',
      ),
    )
    await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled(), { timeout: 2000 })
    const firstBody = hoisted.shopPreview.mock.calls[0]?.[0] as ShopTradeRequest
    expect(firstBody.receive_items).toEqual([
      { sku: floatlessItem.sku, qty: 4, expected_unit_price_cents: 10_000 },
    ])
    expect(firstBody.receive_items[0]).not.toHaveProperty('instance_id')

    await user.click(within(floatlessCard).getByRole('button', { name: /Decrease ★ knife quantity/i }))
    await waitFor(
      () => {
        const calls = hoisted.shopPreview.mock.calls
        const last = calls[calls.length - 1]?.[0] as ShopTradeRequest
        expect(last.receive_items).toEqual([
          { sku: floatlessItem.sku, qty: 3, expected_unit_price_cents: 10_000 },
        ])
      },
      { timeout: 2000 },
    )
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled(), { timeout: 2000 })
    await user.click(submit)

    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    const receiveLine = within(dialog).getByTestId('shop-confirm-receive-line')
    expect(receiveLine).toHaveAttribute('data-kind', 'bulk')
    expect(receiveLine).toHaveTextContent('★ Knife')
    expect(receiveLine).toHaveTextContent('×3')
    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    const [executeBody] = hoisted.shopExecute.mock.calls[0] as [ShopTradeRequest, string]
    expect(executeBody.receive_items).toEqual([
      { sku: floatlessItem.sku, qty: 3, expected_unit_price_cents: 10_000 },
    ])

    const resultBanner = await screen.findByTestId('shop-trade-result')
    const resultLine = within(resultBanner).getByTestId('shop-result-receive-lines')
    expect(resultLine.querySelector('[data-kind="bulk"]')).toBeTruthy()
    expect(resultBanner).toHaveTextContent('★ Knife')
    expect(screen.getByTestId('shop-result-purchased-instances')).toHaveTextContent(
      'Added 3 new items to your inventory.',
    )
    expect(screen.getByTestId('shop-result-purchased-instances')).not.toHaveTextContent(
      'inst_bulk_0_1',
    )
  })

  it('clamps a selected bulk quantity when shop stock drops after refresh', async () => {
    const user = userEvent.setup()
    hoisted.catalog = [floatlessItem]
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await user.click(
      cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', floatlessItem.sku),
    )
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 4 of 4')

    hoisted.catalog = [
      {
        ...floatlessItem,
        stock_units: 2,
        purchasable_stock_units: 2,
        effective_available_units: 2,
      },
    ]
    await user.selectOptions(screen.getByLabelText('Sort shop items'), 'price_desc')
    await waitFor(() => {
      expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 2 of 2')
    })
    expect(screen.getByLabelText('★ Knife quantity')).toHaveValue('2')
  })

  it('lets a selected sold-out stack be deselected from the refreshed shop card', async () => {
    const user = userEvent.setup()
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await user.click(
      cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
    )
    expect(
      cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
    ).toHaveAttribute('aria-pressed', 'true')

    hoisted.catalog = [
      {
        ...promoItem,
        in_stock: false,
        effective_available_units: 0,
        stock_units: 0,
        purchasable_stock_units: 0,
      },
      uniqueItem,
    ]
    await user.selectOptions(screen.getByLabelText('Sort shop items'), 'price_desc')
    await waitFor(() =>
      expect(
        screen.getByTestId('shop-grid').querySelector('[data-sku="sticker-103_stack"]'),
      ).toHaveTextContent(/Sold out/),
    )
    const soldOutToggle = cardMainButton(
      screen.getByTestId('shop-grid'),
      'shop-item-card',
      'sticker-103_stack',
    )
    expect(soldOutToggle).toBeEnabled()
    expect(soldOutToggle).toHaveAttribute('aria-pressed', 'true')
    await user.click(soldOutToggle)
    await waitFor(() =>
      expect(
        cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
      ).toHaveAttribute('aria-pressed', 'false'),
    )
  })
})
