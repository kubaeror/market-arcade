import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { ExchangeOffer } from '../../api/types'
import {
  basePreview,
  hoisted,
  inventoryItem,
  renderBuilder,
  resetTradeBuilderMocks,
} from './TradeBuilder.testSupport'

describe('Exchange TradeBuilder CS.MONEY workspace', () => {
  beforeEach(resetTradeBuilderMocks)

  afterEach(() => {
    cleanup()
  })

  it('renders CS.MONEY layout, deep-linked partner book, icons, sort/search/pagination and favorites', async () => {
    const user = userEvent.setup()
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=bot_collector&sort=price_asc',
    })
    expect(screen.getByTestId('trade-offer-bar')).toBeInTheDocument()
    expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument()
    expect(screen.getByTestId('trade-workspace-grid').className).toContain('lg:grid-cols-2')
    expect(screen.getByTestId('trade-inventory-panel')).toBeInTheDocument()
    expect(screen.getByTestId('trade-grid')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Your inventory/ })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByRole('heading', { name: 'Filters' })).toBeInTheDocument()
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Trade partner')).toHaveValue('bot_collector')
    expect(hoisted.lastParams).toMatchObject({ partner: 'bot_collector', sort: 'price_asc' })

    // Partner selector groups every partner kind and keeps locked contacts disabled.
    const partnerSelect = screen.getByLabelText('Trade partner')
    expect(within(partnerSelect).getByRole('group', { name: 'House desk' })).toBeInTheDocument()
    expect(within(partnerSelect).getByRole('group', { name: 'Bot firms' })).toBeInTheDocument()
    expect(within(partnerSelect).getByRole('group', { name: 'Contacts' })).toBeInTheDocument()
    expect(within(partnerSelect).getByRole('group', { name: 'Local profiles' })).toBeInTheDocument()
    expect(
      within(partnerSelect).getByRole('option', { name: 'Locked Contact (locked)' }),
    ).toBeDisabled()
    expect(
      within(partnerSelect).getByRole('option', { name: 'Nova Trader' }),
    ).toBeInTheDocument()

    // Cards keep CS.MONEY price/below-Steam/steam line and inspect/favorite affordances.
    expect(screen.getAllByTestId('trade-item-card').length).toBeGreaterThanOrEqual(3)
    expect(screen.getByText('Below Steam · -3.0%')).toBeInTheDocument()
    expect(screen.getByText('Steam $0.33')).toBeInTheDocument()

    // Sort and URL sync preserve the tab + partner params.
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'below_steam')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('sort=below_steam'),
    )
    await waitFor(() => expect(hoisted.lastParams?.sort).toBe('below_steam'))
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('partner=bot_collector')

    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('only_below_steam=1'),
    )
    expect(hoisted.lastParams?.only_below_steam).toBe(true)

    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Stickers/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('categories=stickers'),
    )
    expect(hoisted.lastParams?.categories).toBe('stickers')

    // Debounced search syncs URL and API params.
    await user.type(screen.getByLabelText('Search Trade inventory'), 'banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 1500 },
    )
    expect(hoisted.lastParams?.search).toBe('banana')
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Pagination writes page to the URL and API query.
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('page=2'))
    expect(hoisted.lastParams?.page).toBe(2)

    // Favorites toggle persists through the shared API and filters the book.
    const star = within(screen.getByTestId('trade-grid')).getAllByRole('button', {
      name: /Add Sticker \| Banana to favorites/,
    })[0]
    await user.click(star)
    expect(hoisted.toggleFavorites[0]).toEqual({ sku: 'sticker-34_stack_fn', favorite: true })
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Favorites only/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('favorites_only=1'),
    )
    expect(hoisted.lastParams?.favorites_only).toBe(true)
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )
    expect(
      within(screen.getByTestId('trade-grid')).getAllByRole('button', {
        name: /Remove Sticker \| Banana from favorites/,
      }).length,
    ).toBeGreaterThan(0)

    // Switching to a local profile keeps filters in the URL and requests that partner book.
    await user.selectOptions(screen.getByLabelText('Trade partner'), 'profile_p_other')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('partner=profile_p_other'),
    )
    await waitFor(() => expect(hoisted.lastParams?.partner).toBe('profile_p_other'))
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('sort=below_steam')
  })

  it('selects items, handles counter preview/auto-cover, message/top-ups, confirm and creates an offer', async () => {
    const user = userEvent.setup()
    const { onCreated } = renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })

    // Select a partner item card and a give inventory card.
    await user.click(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.32/,
      }),
    )
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await waitFor(() => expect(screen.getByText('Partner will counter')).toBeInTheDocument())
    expect(screen.getByTestId('offer-you-receive')).toHaveTextContent('$0.32')

    await user.click(
      within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.33/,
      }),
    )
    await waitFor(() =>
      expect(hoisted.preview.mock.calls.at(-1)?.[0]).toMatchObject({
        partner_id: 'trade_desk',
        give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
        receive_stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
      }),
    )

    // Auto-cover uses the server's countered Vault top-up amount, then previews accept.
    await user.click(screen.getByRole('button', { name: /Auto-cover from Vault balance/ }))
    await waitFor(() =>
      expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('10.00'),
    )
    await waitFor(() => expect(screen.getByText('Partner will accept')).toBeInTheDocument())
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$989.99')

    // Exchange builder preserves partner top-up + message fields in the request body.
    await user.type(screen.getByLabelText('Partner top-up'), '0.10')
    await user.type(screen.getByLabelText('Offer message'), 'Enjoy')
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await waitFor(() =>
      expect(hoisted.preview.mock.calls.at(-1)?.[0]).toMatchObject({
        partner_topup_cents: 10,
        message: 'Enjoy',
      }),
    )

    const bar = screen.getByTestId('trade-offer-bar')
    const submit = within(bar).getByRole('button', { name: 'Request trade' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', {
      name: 'Request trade with VAULT730 Trade Desk?',
    })
    expect(dialog).toHaveTextContent('Vault Balance after')
    expect(dialog).toHaveTextContent('Partner Vault after')
    expect(dialog).toHaveTextContent('Exchange commission')
    expect(dialog).toHaveTextContent('Enjoy')
    expect(dialog).toHaveTextContent('Partner will accept')
    await user.click(within(dialog).getByRole('button', { name: 'Request trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
    expect(hoisted.createOffer.mock.calls[0]?.[0]).toMatchObject({
      partner_id: 'trade_desk',
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
      profile_topup_cents: 1000,
      partner_topup_cents: 10,
      message: 'Enjoy',
    })
    await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1))
    expect(hoisted.counterOffer).not.toHaveBeenCalled()
    expect(await screen.findByText(/Trade accepted|Offer sent/i)).toBeInTheDocument()
  })

  it('keeps legacy decline submission with explicit warning', async () => {
    const user = userEvent.setup()
    hoisted.preview.mockResolvedValue(
      basePreview({
        decision: 'decline',
        reason: 'Partner declines: the offer is below their valuation',
      }),
    )
    renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    await user.click(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.32/,
      }),
    )
    await waitFor(() => expect(screen.getByText('Partner will decline')).toBeInTheDocument())
    const submit = within(screen.getByTestId('trade-offer-bar')).getByRole('button', {
      name: 'Request trade',
    })
    // Decline-warning semantics: unlike /trade, Exchange still allows sending.
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog')
    expect(dialog).toHaveTextContent(
      'The partner is expected to decline these terms — you can still send the offer, or cancel and improve it.',
    )
    await user.click(within(dialog).getByRole('button', { name: 'Request trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
  })

  it('surfaces preview affordability/item blockers, partner Vault after and accessible disabled reason', async () => {
    const user = userEvent.setup()
    renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    const bar = screen.getByTestId('trade-offer-bar')
    const submit = within(bar).getByRole('button', { name: 'Request trade' })
    expect(submit).toBeDisabled()
    expect(submit).toHaveAttribute('aria-describedby', 'trade-offer-status')
    expect(within(bar).getByTestId('trade-offer-status')).toHaveTextContent(
      'Add items or a Vault top-up to start an offer.',
    )
    expect(screen.getByText('Partner has $100,000.00')).toBeInTheDocument()

    hoisted.preview.mockResolvedValue(
      basePreview({
        items_valid: false,
        profile_can_afford: false,
        partner_can_afford: false,
        partner_vault_balance_cents: 500,
        partner_required_vault_cents: 700,
        reason: 'Items stale or unaffordable',
      }),
    )
    await user.click(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.32/,
      }),
    )
    const blockers = await screen.findByTestId('trade-offer-blockers')
    expect(blockers).toHaveAttribute('role', 'alert')
    expect(blockers).toHaveTextContent(
      'Some selected items are locked on Vault/Trade, escrowed or no longer available.',
    )
    expect(blockers).toHaveTextContent(
      'Your Vault Balance cannot cover the top-up and commission.',
    )
    expect(blockers).toHaveTextContent('The partner cannot cover its Vault top-up.')
    expect(screen.getByTestId('offer-partner-balance-after')).toHaveTextContent(
      'Partner Vault after -$2.00',
    )
    expect(within(bar).getByTestId('trade-offer-status')).toHaveTextContent(
      'Items stale or unaffordable',
    )
    expect(submit).toBeDisabled()
    expect(submit).toHaveAttribute('aria-describedby', 'trade-offer-status')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('prefills a counter draft, syncs partner URL, and sends a counter offer', async () => {
    const user = userEvent.setup()
    const draftOffer: ExchangeOffer = {
      id: 'xoff_000001',
      profile_id: 'p_me',
      partner_id: 'contact_iris',
      partner_actor: 'contact_iris',
      model: 'collector',
      initiator: 'profile',
      status: 'countered',
      profile_gives_instances: [],
      profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_receives_instances: [],
      profile_receives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 250,
      partner_topup_cents: 10,
      commission_bps: 300,
      commission_cents: 1,
      profile_gives_value_cents: 33,
      partner_gives_value_cents: 32,
      message: 'Original note',
      decline_reason: null,
      counter_profile_topup_cents: 500,
      counter_of: null,
      created_at_ms: 0,
      expires_at_ms: 2_000_000,
      settlement: null,
    }
    const onDraftConsumed = vi.fn()
    const { onCreated } = renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk',
      draft: { offer: draftOffer, counterId: 'xoff_000001' },
      onDraftConsumed,
    })
    await waitFor(() => expect(onDraftConsumed).toHaveBeenCalled())
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toBe(
        '/exchange?tab=trade&partner=contact_iris',
      ),
    )
    expect(screen.getByLabelText('Trade partner')).toHaveValue('contact_iris')
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('2.50')
    expect(screen.getByLabelText('Partner top-up')).toHaveValue('0.10')
    expect(screen.getByLabelText('Offer message')).toHaveValue('Original note')
    expect(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Remove.*Sticker \| Banana/,
      }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(
      within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
        name: /Remove.*Sticker \| Banana/,
      }),
    ).toHaveAttribute('aria-pressed', 'true')

    const submit = within(screen.getByTestId('trade-offer-bar')).getByRole('button', {
      name: 'Send counter offer',
    })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Send counter offer?' })
    expect(dialog).toHaveTextContent('Vault Balance after')
    await user.click(within(dialog).getByRole('button', { name: 'Send counter offer' }))
    await waitFor(() => expect(hoisted.counterOffer).toHaveBeenCalledTimes(1))
    expect(hoisted.counterOffer.mock.calls[0]?.[0]).toBe('xoff_000001')
    expect(hoisted.counterOffer.mock.calls[0]?.[1]).toMatchObject({
      partner_id: 'contact_iris',
      give_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 250,
      partner_topup_cents: 10,
      message: 'Original note',
    })
    expect(hoisted.createOffer).not.toHaveBeenCalled()
    await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1))
  })

  it('sanitizes non-tradable and missing counter draft give lines before prefilling', async () => {
    hoisted.inventory = [
      inventoryItem,
      {
        ...inventoryItem,
        id: 'stk_key',
        stack_id: 'stk_key',
        sku: 'key-cs20_stack',
        name: 'CS20 Case Key',
        base_name: 'CS20 Case Key',
        qty: 5,
        tradable: false,
      },
    ]
    const draftOffer: ExchangeOffer = {
      id: 'xoff_000002',
      profile_id: 'p_me',
      partner_id: 'contact_iris',
      partner_actor: 'contact_iris',
      model: 'collector',
      initiator: 'profile',
      status: 'countered',
      profile_gives_instances: ['inst_missing'],
      profile_gives_stacks: [
        { sku: 'key-cs20_stack', qty: 2 },
        { sku: 'sticker-34_stack', qty: 5 },
        { sku: 'gone-sku_stack', qty: 1 },
      ],
      profile_receives_instances: [],
      profile_receives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 0,
      partner_topup_cents: 0,
      commission_bps: 300,
      commission_cents: 1,
      profile_gives_value_cents: 33,
      partner_gives_value_cents: 32,
      message: '',
      decline_reason: null,
      counter_profile_topup_cents: null,
      counter_of: null,
      created_at_ms: 0,
      expires_at_ms: 2_000_000,
      settlement: null,
    }
    const onDraftConsumed = vi.fn()
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk',
      draft: { offer: draftOffer, counterId: 'xoff_000002' },
      onDraftConsumed,
    })
    await waitFor(() => expect(onDraftConsumed).toHaveBeenCalled())
    const selectedGive = screen
      .getByTestId('trade-inventory-panel')
      .querySelectorAll('button[aria-pressed="true"]')
    expect(selectedGive).toHaveLength(1)
    expect(
      within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
        name: /Remove.*Sticker \| Banana/,
      }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()
    // Valid stack quantity is clamped to owned inventory (3) and missing/non-tradable lines dropped.
    expect(screen.getByTestId('trade-inventory-panel')).toHaveTextContent('3 selected')
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    const previewBody = hoisted.preview.mock.calls.at(-1)?.[0] as {
      give_stacks: Array<{ sku: string; qty: number }>
      give_instances: string[]
    }
    expect(previewBody.give_instances).toEqual([])
    expect(previewBody.give_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 3 }])
  })
})
