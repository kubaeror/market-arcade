import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import {
  makeUpgradePreview,
  makeUpgradeStepPreview,
} from '../../test/gamesFixtures'
import {
  UpgraderLadderBuilder,
  type UpgraderLadderStep,
} from './UpgraderLadderBuilder'

function Harness({
  initial,
  preview = null,
  disabled = false,
}: {
  initial: UpgraderLadderStep[]
  preview?: ReturnType<typeof makeUpgradePreview> | null
  disabled?: boolean
}) {
  const [steps, setSteps] = useState(initial)
  const [active, setActive] = useState(0)
  return (
    <UpgraderLadderBuilder
      steps={steps}
      activeIndex={active}
      onActiveIndexChange={setActive}
      onStepsChange={setSteps}
      preview={preview}
      disabled={disabled}
    />
  )
}

const step = (id: string, targetSku: string | null): UpgraderLadderStep => ({
  id,
  targetSku,
})

describe('UpgraderLadderBuilder', () => {
  it('renders all-or-nothing plan copy and per-step server preview values', () => {
    render(
      <Harness
        initial={[
          step('s1', 'skin-first'),
          step('s2', 'skin-second'),
        ]}
        preview={makeUpgradePreview({
          steps: [
            makeUpgradeStepPreview({
              step: 1,
              target_sku: 'skin-first',
              target_name: 'First Target',
              stake_value_cents: 10_000,
              target_expected_value_cents: 20_000,
              raw_chance_bps: 4_750,
              chance_bps: 4_750,
              expected_prize_value_cents: 9_500,
            }),
            makeUpgradeStepPreview({
              step: 2,
              target_sku: 'skin-second',
              target_name: 'Second Target',
              stake_value_cents: 20_000,
              target_expected_value_cents: 40_000,
              raw_chance_bps: 4_750,
              chance_bps: 4_750,
              expected_prize_value_cents: 19_000,
            }),
          ],
          cumulative_success_bps: 2_256,
          cumulative_expected_prize_value_cents: 12_345,
        })}
      />,
    )
    const copy = screen.getByTestId('upgrader-ladder-copy')
    expect(copy).toHaveTextContent(/All steps must win in order/i)
    expect(copy).toHaveTextContent(/Only the final target pays/i)
    expect(copy).toHaveTextContent(/loss ends the plan/i)
    expect(copy).toHaveTextContent(/no stop or cash-out/i)
    expect(copy).toHaveTextContent(/1-step plan stops on its win/i)

    const steps = screen.getAllByTestId('upgrader-ladder-step')
    expect(steps).toHaveLength(2)
    expect(steps[0]).toHaveTextContent('First Target')
    expect(steps[0]).toHaveTextContent('47.50%')
    expect(steps[0]).toHaveTextContent('$95.00')
    expect(steps[1]).toHaveTextContent('Second Target')
    expect(steps[1]).toHaveTextContent('$190.00')
  })

  it('appends and removes steps in order and caps at five steps', async () => {
    const user = userEvent.setup()
    render(
      <Harness
        initial={[
          step('s1', 'skin-first'),
          step('s2', 'skin-second'),
        ]}
      />,
    )
    await user.click(screen.getByRole('button', { name: 'Add step' }))
    let steps = screen.getAllByTestId('upgrader-ladder-step')
    expect(steps).toHaveLength(3)
    expect(screen.getByRole('button', { name: /Select step 3/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    await user.click(screen.getByRole('button', { name: /Remove step 1/i }))
    steps = screen.getAllByTestId('upgrader-ladder-step')
    expect(steps).toHaveLength(2)
    expect(steps[0]).toHaveAttribute('data-target-sku', 'skin-second')

    await user.click(screen.getByRole('button', { name: 'Add step' }))
    await user.click(screen.getByRole('button', { name: 'Add step' }))
    await user.click(screen.getByRole('button', { name: 'Add step' }))
    expect(screen.getAllByTestId('upgrader-ladder-step')).toHaveLength(5)
    expect(screen.getByRole('button', { name: 'Add step' })).toBeDisabled()
  })

  it('keeps the selected target name while preview is unavailable and humanizes fallback labels', () => {
    render(
      <Harness
        initial={[
          { ...step('s1', 'skin-awp-dragon-lore_fn_normal'), targetName: 'AWP | Dragon Lore' },
          step('s2', 'skin-unknown-dragon_fn_normal'),
          step('s3', '???'),
        ]}
      />,
    )
    const steps = screen.getAllByTestId('upgrader-ladder-step')
    expect(steps[0]).toHaveTextContent('AWP | Dragon Lore')
    expect(steps[0]).not.toHaveTextContent('skin-awp-dragon-lore_fn_normal')
    expect(steps[0]).toHaveTextContent(/No valid preview yet/i)
    expect(steps[1]).toHaveTextContent('Unknown Dragon (Factory New)')
    expect(steps[1]).not.toHaveTextContent('skin-unknown-dragon_fn_normal')
    expect(steps[2]).toHaveTextContent('Target item')
    expect(steps[2]).not.toHaveTextContent('???')
  })

  it('disables editing while a request is submitting', async () => {
    const user = userEvent.setup()
    const onStepsChange = vi.fn()
    render(
      <UpgraderLadderBuilder
        steps={[step('s1', 'skin-first'), step('s2', 'skin-second')]}
        activeIndex={0}
        onActiveIndexChange={vi.fn()}
        onStepsChange={onStepsChange}
        disabled
      />,
    )
    expect(screen.getByRole('button', { name: 'Add step' })).toBeDisabled()
    expect(screen.getByRole('button', { name: /Remove step 1/i })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: /Select step 1/i }))
    expect(onStepsChange).not.toHaveBeenCalled()
  })
})
