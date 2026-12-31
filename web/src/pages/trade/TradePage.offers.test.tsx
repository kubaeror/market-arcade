import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import {
  basePreview,
  collectorPartner,
  hoisted,
  lockedPartner,
  partner,
  renderPage,
  resetTradePageMocks,
  siteItem,
} from './TradePage.testSupport'

describe('TradePage', () => {
  beforeEach(resetTradePageMocks)

  afterEach(() => {
    cleanup()
  })

  it('supports full-stack default selection and partial stack quantities in the offer request', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    await user.click(siteCard)
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks[0]?.qty).toBe(5)
    })
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 5 of 5')
    const qtyInput = await screen.findByLabelText('Sticker | Banana quantity')
    expect(qtyInput).toHaveValue('5')
    await user.clear(qtyInput)
    await user.type(qtyInput, '3')
    await user.tab()
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks[0]?.qty).toBe(3)
    })
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 3 of 5')
    expect(within(screen.getByTestId('trade-offer-bar')).getByText(/3 items/)).toBeInTheDocument()
  })

  it('handles declined preview and submit errors with accessible feedback', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.preview.mockResolvedValue(
      basePreview({
        decision: 'decline',
        reason: 'Partner declines: the offer is below their valuation',
      }),
    )
    renderPage('/trade')
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    await screen.findByText('Partner will decline')
    expect(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })).toBeDisabled()

    hoisted.preview.mockImplementation(async (body: { profile_topup_cents: number }) =>
      basePreview({ profile_topup_cents: body.profile_topup_cents }),
    )
    await user.type(screen.getByLabelText('Your Vault top-up'), '10.00')
    await screen.findByText('Partner will accept')
    hoisted.createOffer.mockRejectedValueOnce(new Error('Server exploded'))
    const tradeButton = within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })
    await waitFor(() => expect(tradeButton).toBeEnabled())
    await user.click(tradeButton)
    const dialog = await screen.findByRole('dialog', { name: /Confirm trade with/ })
    await user.click(within(dialog).getByRole('button', { name: 'Confirm trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
    expect((await screen.findAllByText('Server exploded')).length).toBeGreaterThan(0)
    expect(screen.getByRole('dialog', { name: /Confirm trade with/ })).toBeInTheDocument()
  })

  it('applies server suggestions with auto top-up and exposes cover difference from preview', async () => {
    const user = userEvent.setup({ delay: null })
    const suggestion = {
      kind: 'single',
      receive_instances: [],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      receive_lines: [
        {
          side: 'receive',
          instance_id: null,
          sku: 'sticker-34_stack',
          qty: 1,
          fvm_cents: 32,
          partner_value_cents: 32,
        },
      ],
      receive_items: [siteItem],
      partner_value_cents: 32,
      give_value_cents: 33,
      commission_cents: 1,
      profile_topup_cents: 250,
      profile_required_vault_cents: 251,
      vault_balance_after_cents: 99_749,
      decision: 'accept',
      fit_bps: 9_000,
      score: -300,
      topup_needed: true,
    }
    hoisted.suggest.mockResolvedValue({
      revision: 1,
      world_time_ms: 1_000_000,
      partner: basePreview().partner,
      give_value_cents: 33,
      commission_bps: 300,
      vault_balance_cents: 100_000,
      topup_budget_cents: 100_000,
      total_budget_cents: 100_033,
      include_topup: true,
      suggestions: [suggestion],
      upgrade_targets: [{ ...suggestion, kind: 'upgrade', partner_value_cents: 40 }],
    })
    renderPage('/trade')
    const inventoryCard = within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.33/,
    })
    await user.click(inventoryCard)
    await waitFor(() => expect(hoisted.suggest).toHaveBeenCalled())
    expect(hoisted.suggest.mock.calls[0]?.[0]).toMatchObject({
      partner: 'trade_desk',
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
    })
    const panel = await screen.findByTestId('trade-up-suggestions')
    expect(within(panel).getByText('What you can get')).toBeInTheDocument()
    expect(within(panel).getByText('Trade up to')).toBeInTheDocument()
    const applyButtons = await within(panel).findAllByRole('button', { name: /^Apply .*Sticker \| Banana/ })
    await user.click(applyButtons[0])
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('2.50'),
    )
    await waitFor(() => {
      const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Sticker \| Banana.*\$0\.32/,
      })
      expect(siteCard).toHaveAttribute('aria-pressed', 'true')
    })
    // Select only the site card with zero top-up -> preview counters -> Cover difference.
    hoisted.suggest.mockResolvedValue({
      ...(await hoisted.suggest.mock.results[0].value),
      suggestions: [],
      upgrade_targets: [],
    })
    await user.click(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Clear' }))
    const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    await user.click(siteCard)
    const cover = await within(panel).findByRole('button', { name: /Cover difference/ })
    expect(cover).toHaveTextContent('$10.00')
    await user.click(cover)
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('10.00'),
    )
  })

  it('supports bulk selection, budget selection, favorites, lock filters, presets and recent searches', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.partners = [partner, collectorPartner, lockedPartner]
    renderPage('/trade')
    // Grouped partner dropdown.
    expect(screen.getByRole('group', { name: 'House desk' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Bot firms' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Contacts' })).toBeInTheDocument()

    // Bulk mode + select all visible + clear.
    await user.click(screen.getByRole('button', { name: 'Bulk select' }))
    expect(screen.getAllByTestId('trade-card-checkbox').length).toBeGreaterThan(0)
    await user.click(
      within(screen.getByTestId('trade-bulk-bar')).getByRole('button', { name: 'Select all visible' }),
    )
    await waitFor(() =>
      expect(
        within(screen.getByTestId('trade-grid')).getByRole('button', {
          name: /Sticker \| Banana.*\$0\.32/,
        }),
      ).toHaveAttribute('aria-pressed', 'true'),
    )
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 5 }])
    })
    await user.click(
      within(screen.getByTestId('trade-bulk-bar')).getByRole('button', { name: /^Clear$/ }),
    )
    await waitFor(() =>
      expect(
        within(screen.getByTestId('trade-grid')).getByRole('button', {
          name: /Sticker \| Banana.*\$0\.32/,
        }),
      ).toHaveAttribute('aria-pressed', 'false'),
    )

    // Select all within budget calls server with side, category limit and applies selection.
    expect(screen.getByLabelText('Bulk selection side')).toBeInTheDocument()
    await user.selectOptions(screen.getByLabelText('Max selected per category'), '3')
    await user.click(screen.getByRole('button', { name: 'Select all within budget' }))
    await waitFor(() => expect(hoisted.selectBudget).toHaveBeenCalled())
    expect(hoisted.selectBudget.mock.calls[0]?.[0]).toMatchObject({
      partner: 'trade_desk',
      side: 'receive',
      max_per_category: 3,
      qty: 1,
    })
    await waitFor(() =>
      expect(
        within(screen.getByTestId('trade-grid')).getByRole('button', {
          name: /Sticker \| Banana.*\$0\.32/,
        }),
      ).toHaveAttribute('aria-pressed', 'true'),
    )

    // Favorite star persists via API; Favorites only filter syncs URL/API.
    const star = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add Sticker \| Banana to favorites/,
    })
    await user.click(star)
    expect(hoisted.toggleFavorites[0]).toEqual({
      sku: 'sticker-34_stack',
      favorite: true,
    })
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Favorites only/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('favorites_only=1'))
    expect(hoisted.lastParams?.favorites_only).toBe(true)
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Lock filters: Locked and Ending soon with window + sort.
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('button', { name: 'Locked on Vault/Trade' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('lock=locked'))
    await user.click(screen.getByRole('button', { name: 'Ending soon' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('lock=ending_soon'))
    await user.selectOptions(screen.getByLabelText('Ending soon window'), '21600000')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('ending_within_ms=21600000'))
    expect(hoisted.lastParams?.lock).toBe('ending_soon')
    expect(hoisted.lastParams?.ending_within_ms).toBe(21600000)
    // Switching away from Ending soon clears the hidden window so results are not empty.
    await user.click(screen.getByRole('button', { name: 'Instant only' }))
    await waitFor(() => expect(hoisted.lastParams?.lock).toBe('instant'))
    expect(hoisted.lastParams?.ending_within_ms).toBeUndefined()
    await waitFor(() => expect(screen.getByTestId('location').textContent).not.toContain('ending_within_ms'))
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'ending_soon')
    await waitFor(() => expect(hoisted.lastParams?.sort).toBe('ending_soon'))

    // Float < 0.10 preset is available and applies.
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.selectOptions(screen.getByLabelText('Saved filters'), 'preset_float_010')
    await user.click(screen.getByRole('button', { name: 'Apply' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('float_max_micro=100000'))

    // Recent searches saved per profile and re-applicable.
    const search = screen.getByLabelText('Search Trade inventory')
    await user.clear(search)
    await user.type(search, 'banana')
    await waitFor(
      () => expect(window.localStorage.getItem('vault_trade_recent_searches_p_me')).toContain('banana'),
      { timeout: 4_000 },
    )
    await waitFor(() => expect(screen.getByLabelText('Recent searches')).toBeInTheDocument())
    await user.clear(search)
    await user.type(search, 'knife')
    await waitFor(
      () => expect(window.localStorage.getItem('vault_trade_recent_searches_p_me')).toContain('knife'),
      { timeout: 4_000 },
    )
    await user.selectOptions(screen.getByLabelText('Recent searches'), 'banana')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('search=banana'))
  })
})
