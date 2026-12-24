import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { EMPTY_AUTO_FILE_FORM } from '../../lib/autoFile'
import { AutoFileRuleForm } from './AutoFileRuleForm'

function renderForm() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={client}>
      <AutoFileRuleForm
        form={{ ...EMPTY_AUTO_FILE_FORM, lockerId: 'locker_1' }}
        formError={null}
        creating={false}
        categories={[{ id: 'cases_capsules', name: 'Cases & Capsules', slug: 'cases', order: 1 }]}
        lockers={[{ id: 'locker_1', name: 'Main Shelf' } as never]}
        onChange={vi.fn()}
        onCancel={vi.fn()}
        onCreate={vi.fn()}
      />
    </QueryClientProvider>,
  )
}

describe('AutoFileRuleForm', () => {
  it('renders human source labels instead of raw source keys', () => {
    renderForm()
    const sourceSelect = screen.getByLabelText('Condition source')
    expect(sourceSelect).toHaveTextContent('Trade-Up')
    expect(sourceSelect).toHaveTextContent('Quest reward')
    expect(sourceSelect).not.toHaveTextContent('trade_up')
    expect(sourceSelect).not.toHaveTextContent('quest_reward')
  })
})
