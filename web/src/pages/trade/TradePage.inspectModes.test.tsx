import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import type { TradeInventoryItem } from '../../api/types'
import {
  basePreview,
  hoisted,
  partner,
  renderPage,
  resetTradePageMocks,
  siteItem,
  tradeResponse,
} from './TradePage.testSupport'

describe('TradePage', () => {
  beforeEach(resetTradePageMocks)

  afterEach(() => {
    cleanup()
  })

  it('clears top-up and auto-cover on give side and only sends categories for receive side', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.partners = [partner]
    hoisted.selectBudget.mockImplementation(
      async (body: { side: string; categories?: string[] }) => ({
        revision: 1,
        world_time_ms: 1_000_000,
        partner: basePreview().partner,
        side: body.side,
        selected_instances: [],
        selected_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
        selected_items: body.side === 'give' ? [] : [siteItem],
        total_value_cents: 32,
        selected_units: 1,
        budget_cents: 100_000,
        max_per_category: 2,
        per_category: { stickers: 1 },
      }),
    )
    renderPage('/trade?category=stickers')
    await waitFor(() => expect(hoisted.lastParams?.category).toBe('stickers'))

    const autoCover = () =>
      screen.getByRole('button', { name: /Auto-cover from Vault balance/ })
    const topup = () => screen.getByLabelText('Your Vault top-up') as HTMLInputElement

    await user.type(topup(), '5.00')
    await user.click(autoCover())
    expect(autoCover()).toHaveAttribute('aria-pressed', 'true')

    await user.selectOptions(screen.getByLabelText('Bulk selection side'), 'give')
    await user.click(screen.getByRole('button', { name: 'Select all within budget' }))
    await waitFor(() => expect(hoisted.selectBudget).toHaveBeenCalledTimes(1))
    expect(hoisted.selectBudget.mock.calls[0]?.[0]).toMatchObject({
      side: 'give',
      max_per_category: 2,
      qty: 1,
    })
    expect(hoisted.selectBudget.mock.calls[0]?.[0].categories).toBeUndefined()
    await waitFor(() => expect(topup()).toHaveValue(''))
    expect(autoCover()).toHaveAttribute('aria-pressed', 'false')

    await user.type(topup(), '3.00')
    await user.click(autoCover())
    expect(autoCover()).toHaveAttribute('aria-pressed', 'true')
    await user.selectOptions(screen.getByLabelText('Bulk selection side'), 'receive')
    await user.click(screen.getByRole('button', { name: 'Select all within budget' }))
    await waitFor(() => expect(hoisted.selectBudget).toHaveBeenCalledTimes(2))
    expect(hoisted.selectBudget.mock.calls[1]?.[0]).toMatchObject({
      side: 'receive',
      categories: ['stickers'],
      max_per_category: 2,
      qty: 1,
    })
    await waitFor(() => expect(topup()).toHaveValue(''))
    expect(autoCover()).toHaveAttribute('aria-pressed', 'false')
  })

  it('opens the inspect modal with float thresholds, stickers, pedigree, chart and arrow navigation', async () => {
    const user = userEvent.setup({ delay: null })
    const instanceItem: TradeInventoryItem = {
      ...siteItem,
      kind: 'instance',
      instance_id: 'inst_site_1',
      qty: 1,
      category: 'rifles',
      category_name: 'Rifles',
      wear: 'fn',
      wear_name: 'Factory New',
      edition: 'normal',
      float_micro: 67_300,
      pattern_tier: 'doppler_phase_2',
      pattern_label: 'Doppler Phase 2',
      pattern_seed: 42,
      collection: 'test_collection',
      collection_name: 'Test Collection',
      stickers: [
        {
          slot: 0,
          sticker_sku: 'sticker-34_stack',
          name: 'Sticker | Banana',
          image: 'sticker-34.png',
          value_cents: 33,
        },
      ],
      sticker_count: 1,
      sticker_slots: 5,
      sticker_slots_free: 4,
      fvm_cents: 1_000,
      reference_price_cents: 1_200,
      partner_value_cents: 970,
      discount_vs_reference_bps: 1_916,
      below_steam: true,
    }
    hoisted.trade = { ...tradeResponse, items: [instanceItem, siteItem], total: 2 }
    renderPage('/trade')
    await user.click(
      within(screen.getByTestId('trade-grid')).getAllByRole('button', {
        name: /Inspect Sticker \| Banana/,
      })[0],
    )
    const dialog = await screen.findByRole('dialog', { name: 'Sticker | Banana' })
    expect(within(dialog).getByTestId('trade-inspect-float-bar')).toHaveTextContent('0.0673')
    expect(within(dialog).getByText(/FN 0\.00/)).toBeInTheDocument()
    expect(within(dialog).getByText('Doppler Phase 2')).toBeInTheDocument()
    expect(within(dialog).getByText('Sticker | Banana', { selector: 'p' })).toBeInTheDocument()
    expect(within(dialog).getByText(/Slot 1 · \$0\.33/)).toBeInTheDocument()
    expect(within(dialog).getByText('Empty slot 5')).toBeInTheDocument()
    expect(within(dialog).queryByText('Empty slot 6')).not.toBeInTheDocument()
    expect(within(dialog).getByTestId('trade-inspect-pedigree')).toHaveTextContent(/Not eligible/)
    expect(within(dialog).getByTestId('trade-inspect-pedigree')).toHaveTextContent(/0 entries/)
    expect(within(dialog).getByText(/Mini price history/)).toBeInTheDocument()
    expect(within(dialog).getByText(/to browse/)).toBeInTheDocument()
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(within(dialog).getByText(/2 \/ 2/)).toBeInTheDocument())
    expect(within(dialog).getByText(/No individual float for stack items/)).toBeInTheDocument()
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(within(dialog).getByTestId('trade-inspect-float-bar')).toBeInTheDocument())
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Sticker | Banana' })).not.toBeInTheDocument())
  })

  it('switches between partner books and VAULT730 Shop mode with URL sync', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Trade partner')).toHaveValue('trade_desk')

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'shop')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('partner=shop'),
    )
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByTestId('shop-toolbar-hint')).toBeInTheDocument()
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(
      await screen.findByText('No VAULT730 Shop items match these filters'),
    ).toBeInTheDocument()

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'trade_desk')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('partner=shop'),
    )
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Trade partner')).toHaveValue('trade_desk')
  })

  it('deep-links VAULT730 Shop mode from /trade?partner=shop', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade?partner=shop&search=sticker&sort=price_asc')
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(screen.getByLabelText('Search VAULT730 Shop')).toHaveValue('sticker')
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Sort shop items')).toHaveValue('price_asc')
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')
  })
})
