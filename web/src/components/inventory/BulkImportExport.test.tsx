import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { BulkImportExport } from './BulkImportExport'

describe('BulkImportExport', () => {
  it('resolves catalog names in CSV preview, templates and run results', async () => {
    const user = userEvent.setup()
    const names = new Map([
      ['crate-4669_stack', 'CS20 Case'],
      ['sticker-11329_stack', 'Sticker | FlyQuest (Holo)'],
    ])
    const template = {
      id: 't1',
      name: 'Two leg basket',
      legs: [
        { sku: 'crate-4669_stack', qty: 1, price_cents: 225 },
        { sku: 'sticker-11329_stack', qty: 2, price_cents: 100 },
      ],
    }
    const onRunTemplate = vi.fn(async () => ({
      executed: 1,
      failed: 1,
      skipped: 0,
      details: [
        { sku: 'crate-4669_stack', status: 'executed' },
        { sku: 'sticker-11329_stack', status: 'failed', message: 'no bid' },
      ],
    }))
    render(
      <BulkImportExport
        mode="listing"
        exportRows={[]}
        names={names}
        knownSkus={new Set(names.keys())}
        onApplyImport={vi.fn()}
        templates={[template]}
        currentTemplateLegs={template.legs}
        onRunTemplate={onRunTemplate}
      />,
    )

    expect(screen.getByText(/CS20 Case ×1/)).toBeInTheDocument()
    expect(screen.queryByText(/crate-4669_stack/)).not.toBeInTheDocument()

    fireEvent.change(screen.getByLabelText('CSV text'), {
      target: { value: 'sku,name,qty,price_usd\r\ncrate-4669_stack,CS20 Case,2,2.25' },
    })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    expect(screen.getByTestId('bulk-csv-preview')).toHaveTextContent('CS20 Case')

    await user.click(screen.getByRole('button', { name: 'Run template' }))
    await user.click(screen.getByRole('checkbox'))
    await user.click(screen.getByRole('button', { name: 'Confirm run template' }))
    await waitFor(() =>
      expect(screen.getByTestId('template-run-result')).toHaveTextContent('CS20 Case'),
    )
    const result = screen.getByTestId('template-run-result')
    expect(result).toHaveTextContent('Sticker | FlyQuest (Holo)')
    expect(result).not.toHaveTextContent('crate-4669_stack')
    expect(onRunTemplate).toHaveBeenCalledWith(template)
  })
})
