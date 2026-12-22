import { useState } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { useMutation } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'

import type { QuestView } from '../../api/types'
import { useQuestActions, type QuestActions } from '../../hooks/useQuestActions'
import { ToastProvider } from '../ui/ToastProvider'
import { QuestChoiceModal } from './QuestChoiceModal'

const quest = {
  id: 'branch_1',
  title: 'A favour',
  choices: [
    { id: 'help', prompt: 'Help them', journal: 'You helped.', effects: [] },
    { id: 'refuse', prompt: 'Refuse', journal: 'You refused.', effects: [] },
  ],
} as unknown as QuestView

describe('QuestChoiceModal', () => {
  it('resets the real choose mutation once and does not loop when action result identities change', async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const resetCalls = { count: 0 }
    let renders = 0

    function Harness() {
      renders += 1
      const [tick, setTick] = useState(0)
      const actions = useQuestActions()
      const choose = useMutation({
        mutationFn: async () => {
          throw new Error('not called')
        },
      })
      const wrapped = {
        ...actions,
        choose: {
          ...choose,
          reset: () => {
            resetCalls.count += 1
            choose.reset()
          },
        },
      } as unknown as QuestActions
      return (
        <>
          <button type="button" onClick={() => setTick((value) => value + 1)}>
            Force render {tick}
          </button>
          <QuestChoiceModal
            quest={quest}
            open={false}
            contactNames={{}}
            actions={wrapped}
            onClose={() => undefined}
          />
        </>
      )
    }

    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <Harness />
        </ToastProvider>
      </QueryClientProvider>,
    )

    await waitFor(() => expect(resetCalls.count).toBe(1))
    const initialRenders = renders
    expect(initialRenders).toBeLessThan(10)

    fireEvent.click(screen.getByRole('button', { name: /Force render/ }))
    await waitFor(() => expect(renders).toBeGreaterThan(initialRenders))
    // A fresh `actions`/mutation-result object must not re-run reset() on every render.
    expect(resetCalls.count).toBe(1)
    expect(renders).toBeLessThan(initialRenders + 5)
  })
})
