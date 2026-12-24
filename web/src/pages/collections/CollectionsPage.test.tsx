import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { CollectionDetailResponse, CollectionsResponse } from '../../api/types'
import { queryKeys } from '../../api/queryKeys'
import { CollectionsPage } from './CollectionsPage'

const collectionsResponse: CollectionsResponse = {
  items: [
    {
      id: 'collection-set-spy-tech',
      name: 'The Spy Tech Collection',
      release_date: '2026-07-08',
      item_count: 17,
      categories: [{ category: 'rifles', category_name: 'Rifles', count: 17 }],
      preview_items: [
        {
          base_id: 'skin-a',
          name: 'AK-47 | AUTOEXEC',
          image: 'skin-a.webp',
          category: 'rifles',
          rarity: 'rarity_ancient_weapon',
          rarity_name: 'Covert',
          rarity_color: '#eb4b4b',
        },
      ],
      progress: {
        owned_distinct: 3,
        total_distinct: 17,
        owned_units: 4,
        completion_bps: 1765,
        completed: false,
      },
    },
    {
      id: 'collection-set-blacksite',
      name: 'The Blacksite Collection',
      release_date: '2025-01-10',
      item_count: 1,
      categories: [{ category: 'smgs', category_name: 'SMGs', count: 1 }],
      preview_items: [
        {
          base_id: 'skin-b',
          name: 'MP5-SD | Lab Rats',
          image: 'skin-b.webp',
          category: 'smgs',
          rarity: 'rarity_rare_weapon',
          rarity_name: 'Mil-Spec Grade',
          rarity_color: '#4b69ff',
        },
      ],
      progress: {
        owned_distinct: 1,
        total_distinct: 1,
        owned_units: 1,
        completion_bps: 10_000,
        completed: true,
      },
    },
    {
      id: 'collection-4617',
      name: 'CS:GO Graffiti #3 Collection',
      release_date: '2017-02-15',
      item_count: 304,
      categories: [{ category: 'graffiti', category_name: 'Graffiti', count: 304 }],
      preview_items: [
        {
          base_id: 'graffiti-4631_1',
          name: 'Sealed Graffiti | Recoil AK-47',
          image: 'graffiti-4631_1.webp',
          category: 'graffiti',
          rarity: 'rarity_common',
          rarity_name: 'Base Grade',
          rarity_color: '#b0c3d9',
        },
      ],
      progress: {
        owned_distinct: 0,
        total_distinct: 304,
        owned_units: 0,
        completion_bps: 0,
        completed: false,
      },
    },
    {
      id: 'collection-set-aztec',
      name: 'The Aztec Collection',
      release_date: '2013-08-14',
      item_count: 6,
      categories: [{ category: 'rifles', category_name: 'Rifles', count: 6 }],
      preview_items: [
        {
          base_id: 'skin-c',
          name: 'AK-47 | Jungle Spray',
          image: 'skin-c.webp',
          category: 'rifles',
          rarity: 'rarity_common_weapon',
          rarity_name: 'Industrial Grade',
          rarity_color: '#5e98d9',
        },
      ],
      progress: {
        owned_distinct: 0,
        total_distinct: 6,
        owned_units: 0,
        completion_bps: 0,
        completed: false,
      },
    },
  ],
  total: 4,
  viewer_progress: {
    started_count: 2,
    completed_count: 1,
    owned_distinct: 4,
    total_distinct: 328,
    owned_units: 5,
    completion_bps: 122,
  },
  revision: 12,
  world_time_ms: 1_766_210_000_000,
}

const spyDetail: CollectionDetailResponse = {
  id: 'collection-set-spy-tech',
  name: 'The Spy Tech Collection',
  release_date: '2026-07-08',
  item_count: 2,
  categories: [{ category: 'rifles', category_name: 'Rifles', count: 2 }],
  progress: {
    owned_distinct: 1,
    total_distinct: 2,
    owned_units: 1,
    completion_bps: 5000,
    completed: false,
  },
  items: [
    {
      base_id: 'skin-a',
      name: 'AK-47 | AUTOEXEC',
      item_type: 'skin',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rarity_ancient_weapon',
      rarity_name: 'Covert',
      rarity_color: '#eb4b4b',
      image: 'skin-a.webp',
      owned: true,
      owned_units: 1,
    },
    {
      base_id: 'skin-d',
      name: 'AUG | Signal Scanner',
      item_type: 'skin',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rarity_rare_weapon',
      rarity_name: 'Mil-Spec Grade',
      rarity_color: '#4b69ff',
      image: 'skin-d.webp',
      owned: false,
      owned_units: 0,
    },
  ],
  revision: 12,
  world_time_ms: 1_766_210_000_000,
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  const view = render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={['/collections']}>
        <CollectionsPage />
      </MemoryRouter>
    </QueryClientProvider>,
  )
  return { client, ...view }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('CollectionsPage', () => {
  it('renders album cards, filters by status/search and clears empty filters', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.startsWith('/api/collections/collection-set-spy-tech')) {
          return jsonResponse(spyDetail)
        }
        if (url.startsWith('/api/collections')) {
          return jsonResponse(collectionsResponse)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )
    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByText('The Spy Tech Collection')).toBeInTheDocument()
    expect(screen.getAllByTestId('collection-card')).toHaveLength(4)
    expect(screen.getByText('The Blacksite Collection')).toBeInTheDocument()
    expect(screen.getByText('17 items')).toBeInTheDocument()
    expect(screen.getByText('304 items')).toBeInTheDocument()
    expect(screen.getAllByText('Completed').length).toBeGreaterThan(0)
    expect(screen.getByText('Album progress')).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: /Completed/ }))
    expect(screen.getAllByTestId('collection-card')).toHaveLength(1)
    expect(screen.getByText('The Blacksite Collection')).toBeInTheDocument()
    expect(screen.queryByText('The Spy Tech Collection')).toBeNull()

    await user.click(screen.getByRole('tab', { name: /In progress/ }))
    expect(screen.getAllByTestId('collection-card')).toHaveLength(1)
    expect(screen.getByText('The Spy Tech Collection')).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: /Not started/ }))
    expect(screen.getAllByTestId('collection-card')).toHaveLength(2)
    expect(screen.getByText('CS:GO Graffiti #3 Collection')).toBeInTheDocument()
    expect(screen.getByText('The Aztec Collection')).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: /All/ }))
    const search = screen.getByRole('searchbox', { name: 'Search collections' })
    await user.type(search, 'Recoil')
    expect(screen.getAllByTestId('collection-card')).toHaveLength(1)
    expect(screen.getByText('CS:GO Graffiti #3 Collection')).toBeInTheDocument()

    await user.clear(search)
    await user.type(search, 'Aztec')
    expect(screen.getAllByTestId('collection-card')).toHaveLength(1)
    expect(screen.getByText('The Aztec Collection')).toBeInTheDocument()

    await user.clear(search)
    await user.type(search, 'zzzz')
    expect(screen.getByText('No collections match this search')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Clear album filters' }))
    expect(screen.getAllByTestId('collection-card')).toHaveLength(4)
    expect(search).toHaveValue('')
  })

  it('opens collection detail with owned/missing indicators and market links', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/collections/collection-set-spy-tech')) {
        return jsonResponse(spyDetail)
      }
      if (url.startsWith('/api/collections')) {
        return jsonResponse(collectionsResponse)
      }
      return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
    })
    vi.stubGlobal('fetch', fetchMock)
    const user = userEvent.setup()
    renderPage()

    const openButton = await screen.findByRole('button', {
      name: /Open collection .*The Spy Tech Collection/,
    })
    await user.click(openButton)

    const dialog = await screen.findByRole('dialog', { name: 'The Spy Tech Collection' })
    await waitFor(() => expect(within(dialog).getByText('AK-47 | AUTOEXEC')).toBeInTheDocument())
    expect(within(dialog).getByText('AUG | Signal Scanner')).toBeInTheDocument()
    expect(within(dialog).getByText('Owned')).toBeInTheDocument()
    expect(within(dialog).getByText('Missing')).toBeInTheDocument()
    expect(within(dialog).getByText('1 of 2 distinct items owned')).toBeInTheDocument()
    const ownedRow = within(dialog).getAllByTestId('collection-item')[0]
    expect(ownedRow).toHaveAttribute('data-owned', 'true')
    const marketLink = within(dialog).getByRole('link', {
      name: 'Search market for AK-47 | AUTOEXEC',
    })
    expect(marketLink).toHaveAttribute(
      'href',
      `/market?search=${encodeURIComponent('AK-47 | AUTOEXEC')}`,
    )
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/collections/collection-set-spy-tech',
      expect.objectContaining({ credentials: 'same-origin' }),
    )
    await user.click(within(dialog).getByRole('button', { name: 'Close dialog' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('shows an error state with retry recovery', async () => {
    let fail = true
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.startsWith('/api/collections')) {
          if (fail) {
            return jsonResponse({ error: { code: 'internal_error', message: 'Server exploded' } }, 500)
          }
          return jsonResponse(collectionsResponse)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )
    const user = userEvent.setup()
    renderPage()
    expect(await screen.findByText('Could not load the collection album')).toBeInTheDocument()
    expect(screen.getByText('Server exploded')).toBeInTheDocument()
    fail = false
    await user.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('The Spy Tech Collection')).toBeInTheDocument()
  })
})


describe('CollectionsPage stale refresh errors', () => {
  it('keeps cached album cards visible with a compact refresh error banner', async () => {
    let listCalls = 0
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.startsWith('/api/collections')) {
          listCalls += 1
          if (listCalls > 1) {
            return jsonResponse(
              { error: { code: 'internal_error', message: 'Refresh exploded' } },
              500,
            )
          }
          return jsonResponse(collectionsResponse)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )
    const { client } = renderPage()
    expect(await screen.findByText('The Spy Tech Collection')).toBeInTheDocument()
    expect(screen.getAllByTestId('collection-card')).toHaveLength(4)

    await act(async () => {
      await client.invalidateQueries({ queryKey: queryKeys.collections.list })
    })

    expect(await screen.findByText('Refresh failed — showing cached collections')).toBeInTheDocument()
    expect(screen.getByText('Refresh exploded')).toBeInTheDocument()
    expect(screen.getByTestId('collections-grid')).toBeInTheDocument()
    expect(screen.getAllByTestId('collection-card')).toHaveLength(4)
    expect(screen.getByText('The Spy Tech Collection')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('keeps cached modal detail visible with a compact refresh error banner', async () => {
    let detailCalls = 0
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.startsWith('/api/collections/collection-set-spy-tech')) {
          detailCalls += 1
          if (detailCalls > 1) {
            return jsonResponse(
              { error: { code: 'internal_error', message: 'Detail refresh exploded' } },
              500,
            )
          }
          return jsonResponse(spyDetail)
        }
        if (url.startsWith('/api/collections')) {
          return jsonResponse(collectionsResponse)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )
    const user = userEvent.setup()
    const { client } = renderPage()
    await user.click(
      await screen.findByRole('button', { name: /Open collection .*The Spy Tech Collection/ }),
    )
    const dialog = await screen.findByRole('dialog', { name: 'The Spy Tech Collection' })
    await waitFor(() => expect(within(dialog).getByText('AK-47 | AUTOEXEC')).toBeInTheDocument())

    await act(async () => {
      await client.invalidateQueries({
        queryKey: queryKeys.collections.detail('collection-set-spy-tech'),
      })
    })

    const staleDialog = screen.getByRole('dialog', { name: 'The Spy Tech Collection' })
    await waitFor(() =>
      expect(
        within(staleDialog).getByText('Refresh failed — showing cached collection detail'),
      ).toBeInTheDocument(),
    )
    expect(within(staleDialog).getByText('Detail refresh exploded')).toBeInTheDocument()
    expect(within(staleDialog).getByText('AK-47 | AUTOEXEC')).toBeInTheDocument()
    expect(within(staleDialog).getByText('AUG | Signal Scanner')).toBeInTheDocument()
    expect(within(staleDialog).getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})
