import type { BattleMode } from '../../api/games'
import { BattleCasePicker } from '../../components/games/BattleCasePicker'
import { BattleModeSelector } from '../../components/games/BattleModeSelector'
import { MAX_CASES } from './useGamesBattlesPage'

export function GamesBattlesSetup({
  sequence,
  onSequenceChange,
  mode,
  onModeChange,
  opponents,
  onOpponentsChange,
  disabled,
}: {
  sequence: string[]
  onSequenceChange: (next: string[]) => void
  mode: BattleMode
  onModeChange: (next: BattleMode) => void
  opponents: number
  onOpponentsChange: (next: number) => void
  disabled: boolean
}) {
  return (
    <div className="min-w-0 space-y-4">
      <BattleCasePicker
        sequence={sequence}
        onSequenceChange={onSequenceChange}
        disabled={disabled}
        maxCases={MAX_CASES}
      />
      <BattleModeSelector
        mode={mode}
        onModeChange={onModeChange}
        opponents={opponents}
        onOpponentsChange={onOpponentsChange}
        disabled={disabled}
      />
    </div>
  )
}
