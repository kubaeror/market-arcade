import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  ClaimGameProgressionRequest,
  GameProgressionView,
} from '../../api/games'
import {
  GAME_NOW,
  envelope,
  errorResponse,
  jsonResponse,
  makeClaimResult,
  makePassTier,
  makeProgressionView,
  makeSeasonInfo,
} from '../../test/gamesFixtures'
import { GamesProgressionPage } from './GamesProgressionPage'

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => GAME_NOW,
}))

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

interface ClaimCall {
  body: ClaimGameProgressionRequest
  key: string | null
}

type ClaimHandler = (call: ClaimCall & { index: number }) => Response | Promise<Response>

function markClaimed(view: GameProgressionView, body: ClaimGameProgressionRequest) {
  const target = body.target
  if (target.kind === 'pass_tier') {
    return {
      ...view,
      tiers: view.tiers.map((tier) =>
        tier.tier === target.tier
          ? makePassTier({ ...tier, unlocked: true, claimed: true })
          : tier,
      ),
    }
  }
  return {
    ...view,
    missions: view.missions.map((mission) =>
      mission.id === target.mission_id ? { ...mission, claimed: true } : mission,
    ),
  }
}

function setupProgression(options: {
  view?: GameProgressionView
  claimHandler?: ClaimHandler
  progressionHandler?: (callIndex: number) => Response | Promise<Response> | undefined
} = {}) {
  let view = options.view ?? makeProgressionView()
  const progressionCalls = { count: 0 }
  const claimCalls: ClaimCall[] = []

  const fetchMock = vi.fn(async (input: RequestInfo | URL, rawInit?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    const init = rawInit ?? {}
    const method = init.method ?? 'GET'
    const headers = (init.headers ?? {}) as Record<string, string>

    if (url.pathname === '/api/games/progression' && method === 'GET') {
      progressionCalls.count += 1
      const custom = options.progressionHandler?.(progressionCalls.count)
      if (custom) {
        return custom
      }
      return jsonResponse(envelope(view))
    }
    if (url.pathname === '/api/games/progression/claim' && method === 'POST') {
      const body = JSON.parse(String(init.body)) as ClaimGameProgressionRequest
      const call: ClaimCall = { body, key: headers['X-Idempotency-Key'] ?? null }
      claimCalls.push(call)
      const index = claimCalls.length
      if (options.claimHandler) {
        return options.claimHandler({ ...call, index })
      }
      view = markClaimed(view, body)
      return jsonResponse(envelope(makeClaimResult({ target: body.target })))
    }
    if (url.pathname === '/api/me') {
      return errorResponse('session_required', 'No session', 401)
    }
    return errorResponse('not_found', `Unmocked ${method} ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)

  return {
    fetchMock,
    progressionCalls,
    claimCalls,
    getView: () => view,
    setView: (next: GameProgressionView) => {
      view = next
    },
  }
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <MemoryRouter initialEntries={['/games/progression']}>
      <QueryClientProvider client={client}>
        <GamesProgressionPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

describe('GamesProgressionPage', () => {
  it('renders pass, missions, achievements and titles panels with cosmetic-only copy and a preferences link', async () => {
    setupProgression()
    const { container } = renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Arcade Pass' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Season missions' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Achievements' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Titles & badges' })).toBeInTheDocument()
    expect(screen.getAllByText('Spring').length).toBeGreaterThan(0)
    expect(screen.getByTestId('pass-season-countdown')).toHaveTextContent('2d 05h')
    expect(screen.getAllByTestId('mission-item')).toHaveLength(5)
    expect(screen.getAllByTestId('achievement-item')).toHaveLength(12)
    expect(screen.getAllByTestId('earned-title-item')).toHaveLength(2)
    expect(screen.getByTestId('forfeit-warning')).toHaveTextContent(/forfeit/i)

    const prefsLink = screen.getByRole('link', { name: /preferences/i })
    expect(prefsLink).toHaveAttribute('href', '/games/cases')
    expect(prefsLink).toHaveAttribute(
      'title',
      expect.stringMatching(/case detail/i),
    )

    expect(container.textContent).not.toMatch(/\$|cash|currency|wallet/i)
    expect(
      screen.queryByRole('button', { name: /cash|wallet|item/i }),
    ).not.toBeInTheDocument()
  })

  it('shows loading and retryable error states', async () => {
    let resolveFirst: (response: Response) => void = () => undefined
    const first = new Promise<Response>((resolve) => {
      resolveFirst = resolve
    })
    const harness = setupProgression({
      progressionHandler: (index) => (index === 1 ? first : undefined),
    })
    const { unmount } = renderPage()
    expect(screen.getByText(/Loading progression/i)).toBeInTheDocument()
    resolveFirst(jsonResponse(envelope(makeProgressionView())))
    expect(
      await screen.findByRole('heading', { name: 'Arcade Pass' }),
    ).toBeInTheDocument()
    expect(harness.progressionCalls.count).toBe(1)
    unmount()

    const failingFetch = vi
      .fn()
      .mockResolvedValueOnce(
        errorResponse('internal_error', 'Progression exploded', 500),
      )
      .mockResolvedValueOnce(jsonResponse(envelope(makeProgressionView())))
    vi.stubGlobal('fetch', failingFetch)
    renderPage()
    expect(await screen.findByText('Progression exploded')).toBeInTheDocument()
    await userEvent.setup().click(screen.getByRole('button', { name: 'Try again' }))
    expect(
      await screen.findByRole('heading', { name: 'Arcade Pass' }),
    ).toBeInTheDocument()
  })

  it('claims tiers with exact body and key, disables pending buttons, refetches and uses a fresh key after confirmation', async () => {
    const user = userEvent.setup()
    let resolveFirst: (response: Response) => void = () => undefined
    const firstClaim = new Promise<Response>((resolve) => {
      resolveFirst = resolve
    })
    const harness = setupProgression({
      claimHandler: ({ body, index }) => {
        harness.setView(markClaimed(harness.getView(), body))
        if (index === 1) {
          return firstClaim
        }
        return jsonResponse(envelope(makeClaimResult({ target: body.target })))
      },
    })
    // Patch the harness with accessors for the mutable view.
    renderPage()

    const claimTier2 = await screen.findByRole('button', { name: 'Claim tier 2' })
    await user.click(claimTier2)
    await waitFor(() => expect(harness.claimCalls).toHaveLength(1))
    expect(harness.claimCalls[0].body).toEqual({
      season_index: 0,
      target: { kind: 'pass_tier', tier: 2 },
    })
    expect(harness.claimCalls[0].key).toBeTruthy()
    expect(claimTier2).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Claim tier 3' })).toBeDisabled()

    resolveFirst(jsonResponse(envelope(makeClaimResult())))
    await waitFor(() =>
      expect(screen.getByTestId('pass-tier-2')).toHaveAttribute('data-state', 'claimed'),
    )
    await waitFor(() => expect(harness.progressionCalls.count).toBeGreaterThanOrEqual(2))

    const claimTier3 = screen.getByRole('button', { name: 'Claim tier 3' })
    await user.click(claimTier3)
    await waitFor(() => expect(harness.claimCalls).toHaveLength(2))
    expect(harness.claimCalls[1].body).toEqual({
      season_index: 0,
      target: { kind: 'pass_tier', tier: 3 },
    })
    expect(harness.claimCalls[1].key).toBeTruthy()
    expect(harness.claimCalls[1].key).not.toBe(harness.claimCalls[0].key)
  })

  it('claims missions with exact body shape and key', async () => {
    const user = userEvent.setup()
    const harness = setupProgression()
    renderPage()

    const missionButton = await screen.findByRole('button', {
      name: 'Claim mission Mission Badge 1',
    })
    await user.click(missionButton)
    await waitFor(() => expect(harness.claimCalls).toHaveLength(1))
    expect(harness.claimCalls[0].body).toEqual({
      season_index: 0,
      target: {
        kind: 'mission',
        mission_id: 'game_mission_spring_cases_opened',
      },
    })
    expect(harness.claimCalls[0].key).toBeTruthy()
    const firstMission = screen.getAllByTestId('mission-item')[0]
    await waitFor(() => expect(firstMission).toHaveTextContent('Claimed'))
  })

  it('retries an ambiguous network failure with the same idempotency key', async () => {
    const user = userEvent.setup()
    const harness = setupProgression({
      claimHandler: ({ body, index }) => {
        if (index === 1) {
          throw new TypeError('Failed to fetch')
        }
        return jsonResponse(envelope(makeClaimResult({ target: body.target })))
      },
    })
    renderPage()

    await user.click(await screen.findByRole('button', { name: 'Claim tier 2' }))
    const errorAlert = await screen.findByTestId('progression-claim-error')
    expect(errorAlert).toHaveTextContent(/Cannot reach the VAULT730 server/i)
    expect(harness.claimCalls).toHaveLength(1)

    const retry = within(errorAlert).getByRole('button', { name: /Retry claim/i })
    await user.click(retry)
    await waitFor(() => expect(harness.claimCalls).toHaveLength(2))
    expect(harness.claimCalls[1].body).toEqual(harness.claimCalls[0].body)
    expect(harness.claimCalls[1].key).toBe(harness.claimCalls[0].key)
    await waitFor(() =>
      expect(screen.queryByTestId('progression-claim-error')).not.toBeInTheDocument(),
    )
  })

  it('displays stale season claims, refetches the new season and uses its season_index with a fresh key', async () => {
    const user = userEvent.setup()
    let resolveRefetch: (response: Response) => void = () => undefined
    const refetchPromise = new Promise<Response>((resolve) => {
      resolveRefetch = resolve
    })
    const refreshedView = makeProgressionView({
      season: makeSeasonInfo({
        season_index: 3,
        season_number: 15,
        id: 'winter',
        name: 'Winter',
        next_season_id: 'spring',
      }),
    })
    const harness = setupProgression({
      progressionHandler: (index) => (index === 1 ? undefined : refetchPromise),
      claimHandler: ({ body, index }) => {
        if (index === 1) {
          return errorResponse(
            'stale_season_claim',
            'Season rolled over; reload progression',
            409,
          )
        }
        return jsonResponse(
          envelope(
            makeClaimResult({
              target: body.target,
              season_index: body.season_index,
            }),
          ),
        )
      },
    })
    renderPage()

    await user.click(await screen.findByRole('button', { name: 'Claim tier 2' }))
    const alert = await screen.findByTestId('progression-claim-error')
    expect(alert).toHaveTextContent(/Season rolled over/i)
    expect(alert).toHaveTextContent('stale_season_claim')
    expect(within(alert).queryByRole('button', { name: /Retry claim/i })).toBeNull()

    await waitFor(() => expect(harness.progressionCalls.count).toBe(2))
    const pendingButton = screen.getByRole('button', { name: 'Claim tier 2' })
    expect(pendingButton).toBeDisabled()

    resolveRefetch(jsonResponse(envelope(refreshedView)))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Claim tier 2' })).toBeEnabled(),
    )
    expect(screen.getAllByText('Winter').length).toBeGreaterThan(0)

    await user.click(screen.getByRole('button', { name: 'Claim tier 2' }))
    await waitFor(() => expect(harness.claimCalls).toHaveLength(2))
    expect(harness.claimCalls[1].body).toEqual({
      season_index: 3,
      target: { kind: 'pass_tier', tier: 2 },
    })
    expect(harness.claimCalls[1].key).toBeTruthy()
    expect(harness.claimCalls[1].key).not.toBe(harness.claimCalls[0].key)
  })

  it('keeps claim controls disabled until the post-success progression refetch settles', async () => {
    const user = userEvent.setup()
    let resolveRefetch: (response: Response) => void = () => undefined
    const refetchPromise = new Promise<Response>((resolve) => {
      resolveRefetch = resolve
    })
    const harness = setupProgression({
      progressionHandler: (index) => (index === 2 ? refetchPromise : undefined),
    })
    renderPage()

    const claimTier2 = await screen.findByRole('button', { name: 'Claim tier 2' })
    await user.click(claimTier2)
    await waitFor(() => expect(harness.claimCalls).toHaveLength(1))
    await waitFor(() => expect(harness.progressionCalls.count).toBe(2))

    expect(claimTier2).toBeDisabled()
    const claimTier3 = screen.getByRole('button', { name: 'Claim tier 3' })
    expect(claimTier3).toBeDisabled()
    await user.click(claimTier3)
    expect(harness.claimCalls).toHaveLength(1)

    resolveRefetch(jsonResponse(envelope(harness.getView())))
    await waitFor(() =>
      expect(screen.getByTestId('pass-tier-2')).toHaveAttribute('data-state', 'claimed'),
    )
    const nextTier3 = screen.getByRole('button', { name: 'Claim tier 3' })
    await waitFor(() => expect(nextTier3).toBeEnabled())
    await user.click(nextTier3)
    await waitFor(() => expect(harness.claimCalls).toHaveLength(2))
    expect(harness.claimCalls[1].key).not.toBe(harness.claimCalls[0].key)
  })
})
