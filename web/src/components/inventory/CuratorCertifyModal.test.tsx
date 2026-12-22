import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { CertificationPreviewResponse, InventoryItem } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { CuratorCertifyModal } from './CuratorCertifyModal'

const { previewMock, executeMock } = vi.hoisted(() => ({
  previewMock: vi.fn(),
  executeMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  itemSystemsApi: {
    certifyPreview: previewMock,
    certifyExecute: executeMock,
  },
}))

const instance = {
  kind: 'instance',
  id: 'inst_1',
  instance_id: 'inst_1',
  name: 'AK-47 | Redline',
  provenance_eligible: true,
} as unknown as InventoryItem

function previewResponse(overrides: Partial<CertificationPreviewResponse> = {}): CertificationPreviewResponse {
  return {
    revision: 5,
    world_time_ms: 1_000,
    instance_id: 'inst_1',
    sku: 'ak-redline',
    fvm_cents: 10_000,
    eligible: true,
    already_certified: false,
    contact_unlocked: true,
    trust_level: 3,
    required_trust: 3,
    tier: 'choice',
    tier_label: 'Choice',
    score: 80,
    premium_bps: 500,
    fee_cents: 500,
    fee_flat_cents: 300,
    fee_percent_cents: 200,
    fee_min_cents: 100,
    daily_used: 0,
    daily_limit: 3,
    can_certify: true,
    reason: null,
    vault_balance_cents: 10_000,
    ...overrides,
  }
}

function renderModal() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <CuratorCertifyModal open onClose={vi.fn()} instance={instance} />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

afterEach(() => {
  previewMock.mockReset()
  executeMock.mockReset()
})

describe('CuratorCertifyModal execute retry state', () => {
  it('clears a stale execute failure when the retry preview reloads', async () => {
    previewMock.mockResolvedValue(previewResponse())
    executeMock.mockRejectedValue(new Error('certify execute failed'))
    renderModal()

    const certifyButton = await screen.findByRole('button', { name: /Certify · \$5\.00/ })
    await waitFor(() => expect(certifyButton).toBeEnabled())
    fireEvent.click(certifyButton)

    await waitFor(() => expect(executeMock).toHaveBeenCalledWith('inst_1'))
    await waitFor(() => expect(previewMock).toHaveBeenCalledTimes(2))
    const dialog = screen.getByRole('dialog')
    await waitFor(() => {
      expect(within(dialog).queryByText('certify execute failed')).toBeNull()
    })
    expect(within(dialog).getByTestId('certify-status')).toHaveTextContent('Ready to certify.')
  })
})
