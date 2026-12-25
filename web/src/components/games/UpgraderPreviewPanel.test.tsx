import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import {
  makeUpgradePreview,
  makeUpgradePreviewResult,
  makeUpgradeStepPreview,
} from '../../test/gamesFixtures'
import { UpgraderPreviewPanel } from './UpgraderPreviewPanel'

describe('UpgraderPreviewPanel', () => {
  it('renders raw/capped chance, cap/floor flags, disclosure and executes when valid', async () => {
    const user = userEvent.setup()
    const onExecute = vi.fn()
    render(
      <UpgraderPreviewPanel
        result={makeUpgradePreviewResult({
          preview: makeUpgradePreview({
            steps: [
              makeUpgradeStepPreview({
                step: 1,
                target_sku: 'skin-cap',
                target_name: 'Cap Target',
                raw_chance_bps: 9_000,
                chance_bps: 8_000,
                capped: true,
                expected_prize_value_cents: 16_000,
              }),
              makeUpgradeStepPreview({
                step: 2,
                target_sku: 'skin-floor',
                target_name: 'Floor Target',
                stake_value_cents: 20_000,
                target_expected_value_cents: 1_900_000,
                raw_chance_bps: 100,
                chance_bps: 100,
                capped: false,
                expected_prize_value_cents: 19_000,
              }),
            ],
            cumulative_success_bps: 80,
            cumulative_expected_prize_value_cents: 12_345,
          }),
        })}
        structuralValid
        disabledReason={null}
        onExecute={onExecute}
      />,
    )

    const panel = screen.getByTestId('upgrader-preview-panel')
    expect(within(panel).getByTestId('upgrader-preview-raw-chance')).toHaveTextContent('90.00%')
    expect(within(panel).getByTestId('upgrader-preview-chance')).toHaveTextContent('80.00%')
    expect(within(panel).getByTestId('upgrader-preview-capped')).toHaveTextContent(/Capped at 80%/i)
    expect(within(panel).getByTestId('upgrader-preview-floor')).toHaveTextContent(/1% floor/i)
    expect(within(panel).getByTestId('upgrader-preview-cumulative-chance')).toHaveTextContent(
      '0.80%',
    )
    expect(within(panel).getByTestId('upgrader-preview-cumulative-ev')).toHaveTextContent(
      '$123.45',
    )
    expect(panel).toHaveTextContent(/5% house edge/i)
    expect(panel).toHaveTextContent(/1% floor/i)
    expect(panel).toHaveTextContent(/80% cap/i)
    expect(panel).toHaveTextContent(/intrinsic/i)
    expect(within(panel).getByRole('progressbar')).toHaveAttribute('aria-valuenow', '80')

    const execute = screen.getByRole('button', { name: /Execute 2-step plan/i })
    expect(execute).toBeEnabled()
    await user.click(execute)
    expect(onExecute).toHaveBeenCalledTimes(1)
  })

  it('shows business validation errors and disables execution', () => {
    render(
      <UpgraderPreviewPanel
        result={{
          valid: false,
          errors: [
            { code: 'upgrade_target_too_cheap', message: 'Target must exceed stake' },
            { code: 'upgrade_chance_too_low', message: 'Chance below floor' },
          ],
          preview: null,
        }}
        structuralValid
        disabledReason={null}
        onExecute={vi.fn()}
      />,
    )
    const panel = screen.getByTestId('upgrader-preview-panel')
    expect(within(panel).getAllByTestId('upgrader-preview-error')).toHaveLength(2)
    expect(within(panel).getByText('upgrade_target_too_cheap')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_chance_too_low')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeDisabled()
    expect(panel).toHaveTextContent(/Target must exceed stake/i)
  })

  it('shows structural disabled reason and retry same-key network errors', async () => {
    const user = userEvent.setup()
    const onRetryExecute = vi.fn()
    render(
      <UpgraderPreviewPanel
        result={null}
        structuralValid={false}
        disabledReason="Select stake items to preview"
        onExecute={vi.fn()}
        executeError={new TypeError('Failed to fetch')}
        onRetryExecute={onRetryExecute}
      />,
    )
    const panel = screen.getByTestId('upgrader-preview-panel')
    expect(panel).toHaveTextContent(/Select stake items to preview/i)
    expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeDisabled()
    expect(screen.getByText(/Failed to fetch/i)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Retry/i }))
    expect(onRetryExecute).toHaveBeenCalledTimes(1)
  })
})
