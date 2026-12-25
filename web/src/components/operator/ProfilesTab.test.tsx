import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { operatorApi } from '../../api/domainApi'
import type {
  OperatorDeleteProfileResponse,
  OperatorProfileView,
  OperatorProfilesResponse,
  OperatorRetireProfileResponse,
} from '../../api/types'
import { useOperatorProfiles } from '../../hooks/operatorQueries'
import { ToastProvider } from '../ui/ToastProvider'
import { ProfilesTab } from './ProfilesTab'

vi.mock('../../api/domainApi', () => ({
  operatorApi: {
    profiles: vi.fn(),
    retireProfile: vi.fn(),
    deleteProfile: vi.fn(),
  },
}))

const alice: OperatorProfileView = {
  id: 'p_0001',
  name: 'Alice',
  avatar: { initials: 'A', color: '#a34d7a' },
  difficulty: 'standard',
  created_at_ms: 1_766_210_000_000,
  last_played_at_ms: 1_766_210_000_000,
  retired: false,
  retired_at_ms: null,
  balances: { market_cents: 35_000, vault_cents: 35_000 },
  escrow: { market_cents: 0, vault_cents: 0 },
  net_worth_cents: 70_000,
  is_playing: true,
}

const retiredBob: OperatorProfileView = {
  ...alice,
  id: 'p_0002',
  name: 'Bob',
  avatar: { initials: 'B', color: '#4a7aa3' },
  retired: true,
  retired_at_ms: 1_766_220_000_000,
  is_playing: false,
}

function profilesResponse(items: OperatorProfileView[]): OperatorProfilesResponse {
  return {
    items,
    total: items.length,
    active_session: null,
    revision: 2,
    server_time_ms: 1_766_210_000_000,
  }
}

function Harness() {
  const profilesQuery = useOperatorProfiles('op-key')
  return <ProfilesTab operatorKey="op-key" profilesQuery={profilesQuery} />
}

function renderTab() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <Harness />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('ProfilesTab', () => {
  beforeEach(() => {
    vi.mocked(operatorApi.profiles).mockReset()
    vi.mocked(operatorApi.retireProfile).mockReset()
    vi.mocked(operatorApi.deleteProfile).mockReset()
    vi.mocked(operatorApi.profiles).mockResolvedValue(
      profilesResponse([alice, retiredBob]),
    )
  })

  afterEach(() => {
    vi.clearAllMocks()
  })

  it('keeps the Retire flow and exposes Delete for active and retired profiles', async () => {
    const user = userEvent.setup()
    const retired: OperatorRetireProfileResponse = {
      revision: 3,
      profile: { ...alice, retired: true, retired_at_ms: 1_766_210_005_000, is_playing: false },
      session_ended: true,
    }
    vi.mocked(operatorApi.retireProfile).mockResolvedValue(retired)
    renderTab()

    await screen.findByText('Alice')
    expect(screen.getByRole('button', { name: 'Retire' })).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Delete Alice permanently' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Delete Bob permanently' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Retire' }))
    const retireDialog = screen.getByRole('dialog', { name: 'Retire Alice?' })
    expect(retireDialog).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Retire profile' }))
    await waitFor(() => {
      expect(operatorApi.retireProfile).toHaveBeenCalledWith('op-key', 'p_0001')
    })
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent(/Alice retired/)
    })
  })

  it('requires the exact typed name, shows consequences and loading, then refreshes on success', async () => {
    const user = userEvent.setup()
    let resolveDelete: (value: OperatorDeleteProfileResponse) => void = () => undefined
    const pending = new Promise<OperatorDeleteProfileResponse>((resolve) => {
      resolveDelete = resolve
    })
    vi.mocked(operatorApi.deleteProfile).mockReturnValue(pending)
    vi.mocked(operatorApi.profiles)
      .mockResolvedValueOnce(profilesResponse([alice, retiredBob]))
      .mockResolvedValue(profilesResponse([retiredBob]))
    renderTab()

    await screen.findByText('Alice')
    await user.click(screen.getByRole('button', { name: 'Delete Alice permanently' }))
    const dialog = screen.getByRole('dialog', { name: 'Delete Alice permanently?' })
    expect(dialog).toBeInTheDocument()
    expect(dialog).toHaveTextContent(/public terminal history is preserved/i)
    expect(dialog).toHaveTextContent(/open orders/i)
    const input = screen.getByLabelText(/Type Alice to confirm/i)
    const confirm = screen.getByRole('button', { name: 'Delete permanently' })
    expect(confirm).toBeDisabled()

    // Case mismatch or surrounding whitespace does not enable confirmation.
    await user.type(input, 'alice')
    expect(confirm).toBeDisabled()
    await user.clear(input)
    await user.type(input, ' Alice ')
    expect(confirm).toBeDisabled()
    await user.clear(input)
    await user.type(input, 'Alice')
    expect(confirm).toBeEnabled()

    await user.click(confirm)
    await waitFor(() => {
      expect(operatorApi.deleteProfile).toHaveBeenCalledWith('op-key', 'p_0001', 'Alice')
    })
    expect(input).toBeDisabled()
    expect(confirm).toBeDisabled()

    resolveDelete({
      revision: 4,
      deleted_profile_id: 'p_0001',
      deleted_profile_name: 'Alice',
      session_ended: true,
      history_preserved: true,
    })
    await waitFor(() => {
      expect(screen.getByRole('status')).toHaveTextContent(/Profile deleted/)
    })
    expect(screen.getByRole('status')).toHaveTextContent(/public terminal history was preserved/)
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Delete Alice permanently?' }),
      ).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(screen.queryByText('Alice')).not.toBeInTheDocument()
    })
    expect(vi.mocked(operatorApi.profiles).mock.calls.length).toBeGreaterThanOrEqual(2)
  })

  it('autofocuses typed confirmation and closes on Escape without deleting', async () => {
    const user = userEvent.setup()
    renderTab()

    await screen.findByText('Alice')
    const trigger = screen.getByRole('button', { name: 'Delete Alice permanently' })
    await user.click(trigger)
    const dialog = screen.getByRole('dialog', { name: 'Delete Alice permanently?' })
    const input = screen.getByLabelText(/Type Alice to confirm/i)
    await waitFor(() => {
      expect(input).toHaveFocus()
    })
    expect(dialog.contains(document.activeElement)).toBe(true)

    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Delete Alice permanently?' }),
      ).not.toBeInTheDocument()
    })
    expect(operatorApi.deleteProfile).not.toHaveBeenCalled()
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('shows an inline error and keeps the dialog open when deletion fails', async () => {
    const user = userEvent.setup()
    vi.mocked(operatorApi.deleteProfile).mockRejectedValue(
      new Error('profile_delete_blocked: active session remains'),
    )
    renderTab()

    await screen.findByText('Alice')
    await user.click(screen.getByRole('button', { name: 'Delete Bob permanently' }))
    const dialog = screen.getByRole('dialog', { name: 'Delete Bob permanently?' })
    const input = screen.getByLabelText(/Type Bob to confirm/i)
    await user.type(input, 'Bob')
    expect(screen.getByRole('button', { name: 'Delete permanently' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Delete permanently' }))

    await waitFor(() => {
      expect(within(dialog).getByRole('alert')).toHaveTextContent(
        /profile_delete_blocked: active session remains/,
      )
    })
    expect(dialog).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Delete permanently' })).toBeEnabled()
    expect(operatorApi.deleteProfile).toHaveBeenCalledWith('op-key', 'p_0002', 'Bob')
  })
})
