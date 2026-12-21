import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  ActiveProfileSummary,
  BootstrapResponse,
  ProfileSummary,
  ProfilesResponse,
  SelectSessionResponse,
  SessionInfo,
} from '../../api/types'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { ProfilePickerPage } from './ProfilePickerPage'

const activeSummary: ActiveProfileSummary = {
  id: 'p_alice',
  name: 'Alice',
  avatar: { initials: 'AL', color: '#2e5d8f' },
  difficulty: 'standard',
}

const alice: ProfileSummary = {
  id: 'p_alice',
  name: 'Alice',
  avatar: activeSummary.avatar,
  difficulty: 'standard',
  created_at_ms: 1_766_210_000_000,
  last_played_at_ms: 1_766_210_000_000,
  net_worth_cents: 70_500,
}

const bob: ProfileSummary = {
  id: 'p_bob',
  name: 'Bob',
  avatar: { initials: 'BO', color: '#a34d7a' },
  difficulty: 'casual',
  created_at_ms: 1_766_220_000_000,
  last_played_at_ms: null,
  net_worth_cents: 100_000,
}

const activeSession: SessionInfo = {
  session_id: 's_1',
  profile_id: 'p_alice',
  profile_name: 'Alice',
  speed: 1,
  started_at_ms: 1_766_210_000_000,
  last_heartbeat_ms: 1_766_210_005_000,
  catching_up: false,
}

const bootstrap: BootstrapResponse = {
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  catalog_counts: {
    categories: 10,
    rarities: 13,
    collections: 19,
    base_items: 153,
    skus: 1233,
    containers: 14,
  },
  content_counts: {
    contacts: 12,
    quests: 271,
    titles: 26,
    world_events: 5,
    flash_events: 17,
    macro_events: 6,
    predictions: 9,
    rival_challenges: 6,
    firms: 28,
    office_items: 28,
  },
  categories: [],
  difficulties: [
    {
      id: 'casual',
      name: 'Casual',
      description: 'Gentler bots.',
      starting_market_cents: 100000,
      starting_vault_cents: 100000,
      seller_fee_tiers: [{ below_gross_cents: null, rate_bps: 300 }],
      vault_base_markup_bps: 1000,
      vault_base_buyback_margin_bps: 1200,
    },
  ],
  clock: {
    tick_ms: 300000,
    speed_presets: [1, 5],
    offline_catchup_speed: 1,
    heartbeat_seconds: 10,
    inactive_end_seconds: 30,
  },
  active_session: null,
  server_time_ms: 1_766_210_000_000,
}

const profilesResponse: ProfilesResponse = {
  items: [alice, bob],
  total: 2,
  active_session: activeSession,
  revision: 5,
  server_time_ms: 1_766_210_000_000,
}

function jsonResponse(body: unknown, statusCode = 200) {
  return {
    ok: statusCode >= 200 && statusCode < 300,
    status: statusCode,
    text: async () => JSON.stringify(body),
  } as Response
}

describe('ProfilePickerPage switch-profile conflict', () => {
  beforeEach(() => {
    window.localStorage.clear()
    window.sessionStorage.clear()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('opens the switch confirmation on 409 session_active and replaces the session on confirm', async () => {
    const selectCalls: Array<{ profile_id: string; replace: boolean }> = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (url.startsWith('/api/bootstrap')) {
          return jsonResponse(bootstrap)
        }
        if (url.startsWith('/api/profiles') && init?.method === 'GET') {
          return jsonResponse(profilesResponse)
        }
        if (url === '/api/session/select' || url.startsWith('/api/session/select')) {
          const body = JSON.parse(String(init?.body ?? '{}')) as {
            profile_id: string
            replace?: boolean
          }
          selectCalls.push({ profile_id: body.profile_id, replace: Boolean(body.replace) })
          if (!body.replace) {
            return jsonResponse(
              {
                error: {
                  code: 'session_active',
                  message: 'This world is already being played by Alice',
                  active_profile: activeSummary,
                },
              },
              409,
            )
          }
          const response: SelectSessionResponse = {
            revision: 6,
            session: { ...activeSession, session_id: 's_2', profile_id: bob.id, profile_name: bob.name },
            profile: bob,
            offline: { elapsed_real_ms: 0, game_ms: 0, ticks: 0, world_time_ms: 1_766_210_000_000 },
            world_time_ms: 1_766_210_000_000,
            offline_report: null,
            offline_report_pending: false,
          }
          return jsonResponse(response)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const user = userEvent.setup()
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <MemoryRouter initialEntries={['/profiles']}>
            <Routes>
              <Route path="/profiles" element={<ProfilePickerPage />} />
              <Route path="/market" element={<div>Market destination</div>} />
            </Routes>
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )

    const bobHeading = await screen.findByText('Bob')
    const bobCard = bobHeading.closest('article')
    expect(bobCard).not.toBeNull()
    const playButton = bobCard!.querySelector('button')
    expect(playButton).not.toBeNull()
    await user.click(playButton!)

    expect(await screen.findByRole('dialog', { name: /Switch profile/i })).toBeInTheDocument()
    expect(screen.getByText('Currently playing')).toBeInTheDocument()
    expect(selectCalls[0]).toEqual({ profile_id: 'p_bob', replace: false })

    const confirm = screen.getByRole('button', { name: /End session & switch/i })
    await user.click(confirm)

    expect(await screen.findByText('Market destination')).toBeInTheDocument()
    await waitFor(() => expect(selectCalls).toHaveLength(2))
    expect(selectCalls[1]).toEqual({ profile_id: 'p_bob', replace: true })
  })

  it('shows an error state gracefully when the world server is unavailable', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new TypeError('Failed to fetch')
      }),
    )
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <MemoryRouter initialEntries={['/profiles']}>
            <ProfilePickerPage />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(await screen.findByText('The VAULT730 server is unavailable')).toBeInTheDocument()
  })
})
