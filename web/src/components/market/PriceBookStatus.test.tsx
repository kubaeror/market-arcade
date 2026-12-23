import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { MarketDataStatusResponse } from '../../api/types'
import { PriceBookStatus } from './PriceBookStatus'

const absentStatus: MarketDataStatusResponse = {
  revision: 0,
  world_time_ms: 1_766_210_000_000,
  server_time_ms: 1_766_210_000_000,
  available: false,
  filename: 'pricebook.json',
  loaded_version: null,
  loaded_sha256: null,
  source: null,
  fetched_at: null,
  applied_version: null,
  applied_sha256: null,
  applied_fetched_at: null,
  applied_schema_version: null,
  up_to_date: false,
  coverage: null,
  entry_counts: {
    total: 0,
    live_listing: 0,
    suggested_only: 0,
    unavailable: 0,
    illiquid: 0,
    with_history: 0,
    catalog_skus: 0,
    mapped_skus: 0,
    resolved_entries: 0,
    applied_live: 0,
  },
  fallback_counts: {
    missing_market_hash_name: 0,
    missing_entry: 0,
    suggested_only: 0,
    unavailable: 0,
    invalid_reference: 0,
    total: 0,
  },
  confidence_counts: {
    pricebook_live_median: 0,
    catalog_heuristic_fallback: 0,
  },
  age_seconds: null,
  stale: false,
  stale_after_seconds: 604_800,
}

const loadedStatus: MarketDataStatusResponse = {
  revision: 2,
  world_time_ms: 1_766_213_600_000,
  server_time_ms: 1_766_213_600_000,
  available: true,
  filename: 'pricebook.json',
  loaded_version: '1.0.0',
  loaded_sha256: 'a'.repeat(64),
  source: {
    name: 'Skinport public API',
    base_url: 'https://api.skinport.com/v1',
    attribution: 'Data from Skinport public API.',
    caveats: 'Not affiliated with Skinport or Valve.',
  },
  fetched_at: '2026-12-22T00:00:00Z',
  applied_version: '1.0.0',
  applied_sha256: 'a'.repeat(64),
  applied_fetched_at: '2026-12-22T00:00:00Z',
  applied_schema_version: 1,
  up_to_date: true,
  coverage: {
    total_entries: 4,
    live_listing: 2,
    suggested_only: 1,
    unavailable: 1,
    illiquid_entries: 2,
    with_history: 0,
    with_24h_history: 0,
    with_7d_history: 0,
    with_30d_history: 0,
    with_90d_history: 0,
  },
  entry_counts: {
    total: 4,
    live_listing: 2,
    suggested_only: 1,
    unavailable: 1,
    illiquid: 2,
    with_history: 0,
    catalog_skus: 4_108,
    mapped_skus: 4_064,
    resolved_entries: 4,
    applied_live: 2,
  },
  fallback_counts: {
    missing_market_hash_name: 44,
    missing_entry: 4_060,
    suggested_only: 1,
    unavailable: 1,
    invalid_reference: 0,
    total: 4_106,
  },
  confidence_counts: {
    pricebook_live_median: 2,
    catalog_heuristic_fallback: 4_106,
  },
  age_seconds: 3_600,
  stale: false,
  stale_after_seconds: 604_800,
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderStatus(fetchImpl: (input: RequestInfo | URL) => Promise<Response>) {
  const fetchMock = vi.fn(fetchImpl)
  vi.stubGlobal('fetch', fetchMock)
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  })
  const result = render(
    <QueryClientProvider client={queryClient}>
      <PriceBookStatus />
    </QueryClientProvider>,
  )
  return { fetchMock, queryClient, ...result }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('PriceBookStatus', () => {
  it('shows catalog heuristics for an absent PriceBook and expands accessible details', async () => {
    const user = userEvent.setup()
    const { fetchMock } = renderStatus(async () => jsonResponse(absentStatus))

    expect(await screen.findByText('Catalog heuristics')).toBeInTheDocument()
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/market-data/status',
      expect.objectContaining({ method: 'GET' }),
    )
    const region = screen.getByRole('region', { name: 'Reference data status' })
    expect(region).toHaveTextContent(/No PriceBook file loaded or applied/)
    expect(screen.queryByTestId('pricebook-coverage-compact')).not.toBeInTheDocument()
    expect(screen.queryByTestId('pricebook-stale-badge')).not.toBeInTheDocument()

    const detailsButton = screen.getByRole('button', { name: 'Show reference data details' })
    expect(detailsButton).toHaveAttribute('aria-expanded', 'false')
    const controlsId = detailsButton.getAttribute('aria-controls')
    expect(controlsId).toBeTruthy()

    await user.click(detailsButton)
    expect(
      screen.getByRole('button', { name: 'Hide reference data details' }),
    ).toHaveAttribute('aria-expanded', 'true')
    const details = screen.getByTestId('pricebook-details')
    expect(details).toHaveAttribute('id', controlsId)
    expect(
      within(details).getByText(
        'No PriceBook source metadata reported — reference prices use catalog heuristics.',
      ),
    ).toBeInTheDocument()
  })

  it('shows loaded/up-to-date status, source, relative age, counts and explanation', async () => {
    const user = userEvent.setup()
    renderStatus(async () => jsonResponse(loadedStatus))

    expect(await screen.findByText('PriceBook applied · up to date')).toBeInTheDocument()
    expect(screen.getByText('Skinport public API')).toBeInTheDocument()
    expect(screen.getByText('v1.0.0')).toBeInTheDocument()
    expect(screen.getByText('schema v1')).toBeInTheDocument()

    const age = screen.getByTestId('pricebook-fetched-age')
    expect(age).toHaveTextContent('1h ago')
    expect(age).toHaveAttribute('datetime', '2026-12-22T00:00:00Z')

    const compact = screen.getByTestId('pricebook-coverage-compact')
    expect(compact).toHaveTextContent('4 entries')
    expect(compact).toHaveTextContent('2 live listings')
    expect(compact).toHaveTextContent('1 suggested-only')
    expect(compact).toHaveTextContent('1 unavailable')
    expect(compact).toHaveTextContent('2 illiquid')
    expect(compact).toHaveTextContent('0 with history')

    await user.click(screen.getByRole('button', { name: 'Show reference data details' }))
    const details = screen.getByTestId('pricebook-details')
    expect(within(details).getByText('Total entries')).toBeInTheDocument()
    expect(within(details).getByText('Live listings')).toBeInTheDocument()
    expect(within(details).getAllByText('Suggested-only').length).toBeGreaterThan(0)
    expect(within(details).getAllByText('Unavailable').length).toBeGreaterThan(0)
    expect(within(details).getByText('Illiquid')).toBeInTheDocument()
    expect(within(details).getByText('With history')).toBeInTheDocument()

    expect(within(details).getByText('4,108')).toBeInTheDocument()
    expect(within(details).getByText('4,064')).toBeInTheDocument()
    expect(within(details).getByText('4,060')).toBeInTheDocument()
    expect(within(details).getByText('44')).toBeInTheDocument()
    expect(
      within(details).getByText('PriceBook live median').parentElement,
    ).toHaveTextContent('PriceBook live median2')
    expect(
      within(details).getByText('Catalog heuristic fallback').parentElement,
    ).toHaveTextContent('Catalog heuristic fallback4,106')
    expect(within(details).getByText('Data from Skinport public API.')).toBeInTheDocument()
    expect(within(details).getByText('Not affiliated with Skinport or Valve.')).toBeInTheDocument()
    expect(
      within(details).getAllByText(/suggested_price/).length,
    ).toBeGreaterThan(0)
    expect(within(details).getAllByText(/heuristic fallback/i).length).toBeGreaterThan(0)
    expect(
      within(details).getAllByText(/Reference data: live Skinport median/).length,
    ).toBeGreaterThan(0)
  })

  it('distinguishes loaded and applied versions/hashes when out of date', async () => {
    const user = userEvent.setup()
    renderStatus(async () =>
      jsonResponse({
        ...loadedStatus,
        loaded_version: '1.1.0',
        loaded_sha256: 'b'.repeat(64),
        applied_version: '1.0.0',
        applied_sha256: 'a'.repeat(64),
        up_to_date: false,
      }),
    )

    expect(await screen.findByText('PriceBook loaded · applied differs')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Show reference data details' }))
    const details = screen.getByTestId('pricebook-details')
    expect(within(details).getByText('Loaded version').parentElement).toHaveTextContent('1.1.0')
    expect(within(details).getByText('Applied version').parentElement).toHaveTextContent('1.0.0')
    expect(within(details).getByText('Loaded SHA-256')).toBeInTheDocument()
    expect(within(details).getByText('Applied SHA-256')).toBeInTheDocument()
    expect(within(details).getByText('bbbbbbbbbbbb…')).toBeInTheDocument()
    expect(within(details).getByText('aaaaaaaaaaaa…')).toBeInTheDocument()
  })

  it('shows stale warning and age when the fetched timestamp exceeds the threshold', async () => {
    renderStatus(async () =>
      jsonResponse({
        ...loadedStatus,
        age_seconds: 8 * 86_400,
        stale: true,
      }),
    )

    expect(await screen.findByTestId('pricebook-stale-badge')).toHaveTextContent('Stale reference')
    expect(screen.getByTestId('pricebook-fetched-age')).toHaveTextContent('8d ago')
    expect(screen.getByTestId('pricebook-stale-threshold')).toHaveTextContent('older than 7d game time')
  })

  it('reveals full fetched timestamp and explainer copy via accessible tooltips on focus', async () => {
    renderStatus(async () => jsonResponse(loadedStatus))

    const age = await screen.findByTestId('pricebook-fetched-age')
    age.focus()
    const ageTooltip = await screen.findByRole('tooltip')
    expect(ageTooltip).toHaveTextContent('Fetched 22 Dec 2026, 00:00 UTC')
    expect(ageTooltip).toHaveTextContent('2026-12-22T00:00:00Z')
    expect(ageTooltip).toHaveTextContent('Game-time age 3,600s')
    age.blur()
    await waitFor(() => {
      expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()
    })

    const infoButton = screen.getByRole('button', { name: 'About reference data' })
    infoButton.focus()
    const infoTooltip = await screen.findByRole('tooltip')
    expect(infoTooltip).toHaveTextContent('Reference data: live Skinport median')
    expect(infoTooltip).toHaveTextContent('heuristic fallback')
    expect(infoTooltip).toHaveTextContent('suggested_price')
    expect(infoTooltip).toHaveTextContent('status context only')
  })

  it('renders a compact loading state while the status request is pending', async () => {
    renderStatus(() => new Promise<Response>(() => undefined))

    expect(screen.getByRole('status')).toHaveTextContent('Checking reference data…')
    expect(screen.getByRole('region', { name: 'Reference data status' })).toHaveAttribute(
      'aria-busy',
      'true',
    )
  })

  it('shows a compact error fallback and retries without breaking the page', async () => {
    const user = userEvent.setup()
    let calls = 0
    const { fetchMock } = renderStatus(async () => {
      calls += 1
      if (calls === 1) {
        return jsonResponse(
          { error: { code: 'internal_error', message: 'status endpoint failed' } },
          500,
        )
      }
      return jsonResponse(loadedStatus)
    })

    expect(await screen.findByText('Reference data status unavailable.')).toBeInTheDocument()
    expect(screen.getByText('status endpoint failed')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Retry/i }))
    expect(await screen.findByText('PriceBook applied · up to date')).toBeInTheDocument()
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })
})
