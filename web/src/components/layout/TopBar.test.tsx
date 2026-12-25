import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { BootstrapResponse } from '../../api/types'
import { TopBar, type TopBarProps } from './TopBar'

const bootstrap: BootstrapResponse = {
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  catalog_counts: { categories: 16, rarities: 17, collections: 42, base_items: 550, skus: 4108, containers: 29 },
  content_counts: {
    contacts: 12,
    quests: 271,
    titles: 28,
    world_events: 5,
    flash_events: 19,
    macro_events: 6,
    predictions: 9,
    rival_challenges: 8,
    firms: 28,
    office_items: 28,
  },
  categories: [],
  difficulties: [],
  clock: {
    tick_ms: 300_000,
    speed_presets: [1, 5, 10, 25, 100, 250, 1000],
    offline_catchup_speed: 1,
    heartbeat_seconds: 10,
    inactive_end_seconds: 30,
  },
  active_session: null,
  server_time_ms: 1_700_000_000_000,
}

function renderTopBar(overrides: Partial<TopBarProps> = {}) {
  const props: TopBarProps = {
    bootstrap,
    status: undefined,
    me: undefined,
    worldTime: 1_700_000_000_000,
    connection: 'connected',
    unreadCount: 0,
    basketCount: 0,
    vaultCartCount: 0,
    onOpenVaultCart: vi.fn(),
    onOpenNav: vi.fn(),
    onOpenPalette: vi.fn(),
    onOpenNotifications: vi.fn(),
    onOpenRedeem: vi.fn(),
    onOpenBasket: vi.fn(),
    onOpenReport: vi.fn(),
    onOpenInstantSell: vi.fn(),
    ...overrides,
  }
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={['/market']}>
        <TopBar {...props} />
      </MemoryRouter>
    </QueryClientProvider>,
  )
  return props
}

describe('TopBar', () => {
  it('renders the compact shell chrome and triggers the mint Instant Sell flow', async () => {
    const props = renderTopBar({ basketCount: 2, vaultCartCount: 3, unreadCount: 4 })
    const user = userEvent.setup()
    expect(screen.getByRole('link', { name: 'VAULT730 Market' })).toHaveAttribute('href', '/market')
    expect(screen.getByRole('link', { name: 'Market' })).toHaveAttribute('href', '/market')
    expect(screen.getByRole('link', { name: 'VAULT730' })).toHaveAttribute('href', '/vault')
    expect(screen.getByRole('link', { name: 'Games' })).toHaveAttribute('href', '/games')
    expect(screen.getByRole('link', { name: 'Portfolio' })).toHaveAttribute('href', '/portfolio')
    expect(screen.getByRole('button', { name: /Open VAULT730 cart \(3 units\)/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Open basket \(2 legs\)/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Notifications \(4 unread\)/i })).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Instant Sell/i }))
    expect(props.onOpenInstantSell).toHaveBeenCalledTimes(1)
  })

  it('keeps the command-palette search entry visible below the 2xl breakpoint', async () => {
    const props = renderTopBar()
    const user = userEvent.setup()
    const search = screen.getByRole('button', { name: 'Open command palette' })
    expect(search.className).toContain('inline-flex')
    expect(search.className).not.toContain('hidden')
    await user.click(search)
    expect(props.onOpenPalette).toHaveBeenCalledTimes(1)
  })
})
