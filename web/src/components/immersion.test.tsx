import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { DailyRecap, PriceAlertResponse } from '../api/types'
import { ToastProvider } from './ui/ToastProvider'
import { PriceAlertControl } from './market/PriceAlertControl'
import { FirstStepsTour } from './layout/FirstStepsTour'
import { NotificationsDrawer } from './layout/NotificationsDrawer'
import { deepLinkFor, notificationTabFor } from './layout/notificationLinks'
import { NewsDailyRecapCard } from './news/NewsDailyRecapCard'

const { alertsMock, setAlertMock, removeAlertMock } = vi.hoisted(() => ({
  alertsMock: vi.fn(),
  setAlertMock: vi.fn(),
  removeAlertMock: vi.fn(),
}))

vi.mock('../api/endpoints', () => ({
  portfolioApi: {
    priceAlerts: alertsMock,
    setPriceAlert: setAlertMock,
    removePriceAlert: removeAlertMock,
  },
}))

const EMPTY_ALERTS: PriceAlertResponse = {
  revision: 1,
  world_time_ms: 1_800_000_000_000,
  items: [],
  total: 0,
}

function renderWithProviders(ui: React.ReactNode) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <MemoryRouter>{ui}</MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

beforeEach(() => {
  alertsMock.mockReset()
  setAlertMock.mockReset()
  removeAlertMock.mockReset()
  alertsMock.mockResolvedValue(EMPTY_ALERTS)
  setAlertMock.mockImplementation(async (sku: string, aboveCents: number | null, belowCents: number | null) => ({
    ...EMPTY_ALERTS,
    revision: 2,
    items: [
      {
        sku,
        above_cents: aboveCents,
        below_cents: belowCents,
        above_triggered: false,
        below_triggered: false,
      },
    ],
    total: 1,
    alert: {
      sku,
      above_cents: aboveCents,
      below_cents: belowCents,
      above_triggered: false,
      below_triggered: false,
    },
  }))
})

describe('PriceAlertControl', () => {
  it('saves above/below USD targets as integer cents and can remove them', async () => {
    alertsMock.mockResolvedValue({
      ...EMPTY_ALERTS,
      items: [
        {
          sku: 'sticker-34_stack',
          above_cents: 5000,
          below_cents: 2500,
          above_triggered: false,
          below_triggered: false,
        },
      ],
      total: 1,
    })
    removeAlertMock.mockResolvedValue({ ...EMPTY_ALERTS, removed: true })
    renderWithProviders(<PriceAlertControl sku="sticker-34_stack" />)

    const toggle = await screen.findByRole('button', { name: /Price alert for Sticker #34/i })
    fireEvent.click(toggle)
    const above = screen.getByLabelText(/Alert above/i)
    const below = screen.getByLabelText(/Alert below/i)
    expect(above).toHaveValue('50.00')
    expect(below).toHaveValue('25.00')
    fireEvent.change(above, { target: { value: '45.50' } })
    fireEvent.change(below, { target: { value: '12.25' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save target' }))
    await waitFor(() =>
      expect(setAlertMock).toHaveBeenCalledWith('sticker-34_stack', 4550, 1225),
    )

    fireEvent.click(toggle)
    const remove = await screen.findByRole('button', { name: /Remove/i })
    fireEvent.click(remove)
    await waitFor(() => expect(removeAlertMock).toHaveBeenCalledWith('sticker-34_stack'))
  })
})

describe('FirstStepsTour', () => {
  it('walks steps, finishes and can be dismissed with Escape', async () => {
    const onClose = vi.fn()
    render(<FirstStepsTour open onClose={onClose} />)
    expect(await screen.findByTestId('first-steps-tour')).toBeInTheDocument()
    expect(screen.getByText('Welcome to the desk')).toBeInTheDocument()
    expect(screen.getByText('Tour 1 of 6')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Next' }))
    expect(screen.getByText('Two separate balances')).toBeInTheDocument()
    expect(
      screen.getByText(/not visible at your current layout width/i),
    ).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Skip tour' }))
    expect(onClose).toHaveBeenCalledTimes(1)

    onClose.mockClear()
    render(<FirstStepsTour open onClose={onClose} />)
    fireEvent.keyDown(document, { key: 'Escape' })
    await waitFor(() => expect(onClose).toHaveBeenCalled())
  })
})

describe('NewsDailyRecapCard', () => {
  it('renders the daily recap headline, regime, mover and active badges', () => {
    const recap: DailyRecap = {
      day_index: 12,
      world_time_ms: 1_800_000_000_000,
      regime: 'bull',
      index_value_micros: 1_045_000_000,
      change_24h_bps: 245,
      volume_gross_cents: 123_456,
      active_events: ['Streamer Hype'],
      active_boom_kinds: ['sticker_boom'],
      top_mover_sku: 'sticker-34_stack',
      top_mover_name: 'Sticker | Banana',
      top_mover_change_bps: 850,
      headline: 'Day 12 recap: V730 at 1045.00 (2.4%), $1,234.56 volume; Sticker | Banana leads at 8.5%.',
    }
    render(<NewsDailyRecapCard recap={recap} />)
    expect(screen.getByTestId('daily-recap-card')).toBeInTheDocument()
    expect(screen.getByText(/Day 12 recap: V730 at 1045.00/)).toBeInTheDocument()
    expect(screen.getByText('Bull')).toBeInTheDocument()
    expect(screen.getByText('Streamer Hype')).toBeInTheDocument()
    expect(screen.getByText(/Boom: Sticker boom/)).toBeInTheDocument()
    expect(screen.queryByText(/sticker-34_stack/)).not.toBeInTheDocument()
    expect(screen.getAllByText(/Sticker \| Banana/).length).toBeGreaterThan(0)
  })
})

describe('NotificationsDrawer filters', () => {
  it('filters alerts and unread-only items while showing per-filter counts', () => {
    const notifications = [
      {
        id: 1,
        at_ms: 1_800_000_000_000,
        world_time_ms: 1_800_000_000_000,
        kind: 'watchlist_target_alert',
        title: 'Price target hit: Sticker | Banana',
        message: 'Sticker | Banana fell to $0.30.',
        read: false,
      },
      {
        id: 2,
        at_ms: 1_800_000_000_000,
        world_time_ms: 1_800_000_000_000,
        kind: 'boom_started',
        title: 'Sticker Boom is live',
        message: 'Stickers are heating up.',
        read: true,
      },
      {
        id: 3,
        at_ms: 1_800_000_000_000,
        world_time_ms: 1_800_000_000_000,
        kind: 'market_fill',
        title: 'Order filled',
        message: 'Your bid filled.',
        read: false,
      },
      {
        id: 4,
        at_ms: 1_800_000_000_000,
        world_time_ms: 1_800_000_000_000,
        kind: 'promo_started',
        title: 'Promo live: Sticker Boom',
        message: 'Up to -50% on stickers.',
        read: false,
      },
      {
        id: 5,
        at_ms: 1_800_000_000_000,
        world_time_ms: 1_800_000_000_000,
        kind: 'game_wanted_match',
        title: 'Wanted match: AWP | Dragon Lore',
        message: 'A fresh game drop matched your Wanted ad.',
        read: false,
      },
    ]
    renderWithProviders(
      <NotificationsDrawer
        open
        onClose={() => undefined}
        notifications={notifications}
        readIds={[]}
        onMarkRead={() => undefined}
        onMarkAllRead={() => undefined}
      />,
    )
    expect(screen.getByText('Price target hit: Sticker | Banana')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /^Alerts/i }))
    expect(screen.getByText('Price target hit: Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText('Sticker Boom is live')).toBeInTheDocument()
    expect(screen.getByText('Promo live: Sticker Boom')).toBeInTheDocument()
    expect(screen.getByText('Wanted match: AWP | Dragon Lore')).toBeInTheDocument()
    expect(screen.queryByText('Order filled')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Unread only' }))
    expect(screen.getByText('Price target hit: Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText('Sticker Boom is live')).not.toBeInTheDocument()
  })
})

describe('notification deep links for immersion alerts', () => {
  it('maps price targets, auction endings, exchange offers and event/boom starts', () => {
    expect(deepLinkFor('watchlist_target_alert')).toEqual({
      to: '/market',
      label: 'Open Market',
    })
    expect(deepLinkFor('auction_ending_soon')).toEqual({
      to: '/exchange?tab=lots',
      label: 'Open Lot House',
    })
    expect(deepLinkFor('exchange_offer_received')).toEqual({
      to: '/exchange?tab=offers',
      label: 'Open Exchange',
    })
    expect(deepLinkFor('boom_started')).toEqual({
      to: '/news?tab=calendar',
      label: 'Open Calendar',
    })
    expect(deepLinkFor('daily_streak')).toEqual({
      to: '/quests',
      label: 'Open daily contracts',
    })
    expect(deepLinkFor('watchlist_price_alert')).toEqual({
      to: '/vault',
      label: 'Open VAULT730',
    })
    expect(deepLinkFor('promo_started')).toEqual({
      to: '/vault',
      label: 'Open VAULT730',
    })
  })

  it('maps game alert kinds to game history under Alerts without generic watchlist/wanted links', () => {
    for (const kind of [
      'game_watchlist_match',
      'game_wanted_match',
      'game_case_open',
      'game_upgrade_win',
      'game_upgrade_loss',
      'game_battle_win',
      'game_battle_loss',
    ]) {
      expect(deepLinkFor(kind)).toEqual({
        to: '/games/history',
        label: 'Open game history',
      })
      expect(notificationTabFor(kind)).toBe('alerts')
    }
    expect(deepLinkFor('watchlist_price_alert')).toEqual({
      to: '/vault',
      label: 'Open VAULT730',
    })
    expect(deepLinkFor('wanted_match')).toEqual({
      to: '/exchange',
      label: 'Open Exchange',
    })
    expect(notificationTabFor('wanted_match')).toBe('orders')
    expect(deepLinkFor('game_progression_claim')).toEqual({
      to: '/games/progression',
      label: 'Open Arcade Pass',
    })
    expect(notificationTabFor('game_progression_claim')).toBe('alerts')
  })
})
