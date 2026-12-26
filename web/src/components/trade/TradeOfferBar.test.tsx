import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { ExchangePreview } from '../../api/types'
import { TradeOfferBar, type TradeOfferBarProps } from './TradeOfferBar'

const preview = (overrides: Partial<ExchangePreview> = {}): ExchangePreview => ({
  partner: {
    id: 'trade_desk',
    actor_id: 'vault_trade_desk',
    kind: 'trade_desk',
    model: 'trade_desk',
    contact: null,
    profile_id: null,
    unlocked: true,
  },
  give_lines: [],
  receive_lines: [],
  profile_gives_value_cents: 0,
  partner_gives_value_cents: 3_200,
  commission_bps: 300,
  commission_cents: 1,
  profile_topup_cents: 0,
  partner_topup_cents: 0,
  profile_required_vault_cents: 1,
  partner_required_vault_cents: 0,
  profile_vault_balance_cents: 100_000,
  partner_vault_balance_cents: 10_000_000,
  profile_can_afford: true,
  partner_can_afford: true,
  items_valid: true,
  decision: 'counter',
  counter_profile_topup_cents: 1_000,
  reason: 'Partner counters: add 1000 cents Vault Balance to close the gap',
  expires_at_ms: 2_000_000,
  ...overrides,
})

function renderBar(overrides: Partial<TradeOfferBarProps> = {}) {
  const props: TradeOfferBarProps = {
    vaultBalanceCents: 100_000,
    hasTerms: true,
    giveCount: 1,
    receiveCount: 1,
    profileTopup: '',
    partnerTopup: '',
    onProfileTopupChange: vi.fn(),
    onPartnerTopupChange: vi.fn(),
    profileTopupError: null,
    partnerTopupError: null,
    preview: preview(),
    previewLoading: false,
    previewError: null,
    onRetryPreview: vi.fn(),
    autoCover: false,
    onToggleAutoCover: vi.fn(),
    onCoverCounter: vi.fn(),
    onClear: vi.fn(),
    canSubmit: false,
    isPending: false,
    onSubmit: vi.fn(),
    partnerName: 'VAULT730 Trade Desk',
    ...overrides,
  }
  return {
    ...render(
      <MemoryRouter>
        <TradeOfferBar {...props} />
      </MemoryRouter>,
    ),
    props,
  }
}

describe('TradeOfferBar', () => {
  it('starts as a compact summary strip with collapsible mobile terms and tokenized sticky offset', async () => {
    const user = userEvent.setup()
    renderBar()
    const bar = screen.getByTestId('trade-offer-bar')
    expect(bar.className).toContain('top-[var(--shell-sticky-top)]')
    expect(bar.className).toContain('max-h-[min(60dvh,420px)]')
    const centered = bar.querySelector('.mx-auto')
    expect(centered?.className).toContain('max-w-5xl')
    expect(bar.querySelector('.justify-center')).toBeTruthy()
    expect(screen.getByTestId('trade-offer-status').className).toContain('justify-center')
    expect(screen.getByTestId('offer-your-offer')).toHaveTextContent('$0.00')
    expect(screen.getByTestId('offer-you-receive')).toHaveTextContent('$32.00')
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$999.99')
    const terms = document.getElementById('trade-offer-terms') as HTMLElement
    expect(terms.className).toContain('hidden')
    // Decision/reason stay visible in the compact summary strip even when terms are collapsed on mobile.
    const status = screen.getByTestId('trade-offer-status')
    expect(status).toHaveTextContent('Partner will counter')
    expect(status).toHaveTextContent('Partner counters')
    expect(within(status).getByText('Partner will counter')).toHaveAttribute(
      'data-decision-tone',
      'warn',
    )
    const toggle = screen.getByRole('button', { name: /Terms/ })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    await user.click(toggle)
    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(terms.className).toContain('block')
    expect(screen.getByRole('button', { name: /Hide terms/ })).toBeInTheDocument()
  })

  it('renders the single DecisionBadge tone, top-ups, auto-cover and cover counter action', async () => {
    const user = userEvent.setup()
    const { props } = renderBar()
    const decision = screen.getByText('Partner will counter')
    expect(decision).toHaveAttribute('data-decision-tone', 'warn')

    const topup = screen.getByLabelText('Your Vault top-up')
    await user.type(topup, '10.00')
    expect(props.onProfileTopupChange).toHaveBeenCalled()

    await user.click(screen.getByRole('button', { name: /Auto-cover from Vault balance/ }))
    expect(props.onToggleAutoCover).toHaveBeenCalledWith(true)

    await user.click(screen.getByRole('button', { name: /Cover \$10\.00/ }))
    expect(props.onCoverCounter).toHaveBeenCalledWith(1_000)

    const trade = within(screen.getByTestId('trade-offer-bar')).getByRole('button', {
      name: 'Trade',
    })
    expect(trade).toBeDisabled()
    expect(screen.getByRole('link', { name: 'View offers' })).toHaveAttribute(
      'href',
      '/exchange?tab=offers',
    )
  })

  it('surfaces preview and top-up errors in the always-visible status strip', () => {
    renderBar({
      preview: null,
      profileTopupError: 'Top-up is too large',
      previewError: new Error('Preview failed'),
    })
    const status = screen.getByTestId('trade-offer-status')
    expect(status).toHaveTextContent('Top-up is too large')
    expect(status).toHaveTextContent('Preview failed')
  })

  it('shows preview blockers, partner Vault after and links a disabled submit to the reason', () => {
    renderBar({
      preview: preview({
        items_valid: false,
        profile_can_afford: false,
        partner_can_afford: false,
        partner_vault_balance_cents: 500,
        partner_required_vault_cents: 700,
      }),
      canSubmit: false,
      partnerVaultBalanceCents: 100_000,
    })
    const blockers = screen.getByRole('alert')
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
    expect(screen.getByText('Partner has $1,000.00')).toBeInTheDocument()
    const trade = screen.getByRole('button', { name: 'Trade' })
    expect(trade).toBeDisabled()
    expect(trade).toHaveAttribute('aria-describedby', 'trade-offer-status')
  })
})
