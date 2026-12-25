import { CheckCircle2, Circle } from 'lucide-react'

import type { ObjectiveView } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatObjectiveObjective } from '../../lib/quests'
import { ProgressBar } from '../ui/ProgressBar'

export function QuestObjectives({
  objectives,
  optionalObjectives = [],
  compact = false,
}: {
  objectives: ObjectiveView[]
  optionalObjectives?: ObjectiveView[]
  compact?: boolean
}) {
  if (objectives.length === 0 && optionalObjectives.length === 0) {
    return <p className="text-[11px] text-text3">No objectives listed.</p>
  }
  return (
    <div className={cn('space-y-2.5', compact && 'space-y-1.5')}>
      {objectives.map((objective, index) => (
        <ObjectiveRow key={`${objective.kind}:${index}`} objective={objective} compact={compact} />
      ))}
      {optionalObjectives.length > 0 && (
        <div className={cn('space-y-2 rounded-lg border border-dashed border-line p-2.5', compact && 'space-y-1.5 p-2')}>
          <p className="micro-label text-micro text-lavender/80">Optional bonus objectives</p>
          {optionalObjectives.map((objective, index) => (
            <ObjectiveRow key={`opt:${objective.kind}:${index}`} objective={objective} optional compact={compact} />
          ))}
        </div>
      )}
    </div>
  )
}

function ObjectiveRow({
  objective,
  optional = false,
  compact = false,
}: {
  objective: ObjectiveView
  optional?: boolean
  compact?: boolean
}) {
  const display = formatObjectiveObjective(objective)
  const tone = objective.completed ? 'profit' : optional ? 'lavender' : 'lavender-dim'
  return (
    <div className={cn('space-y-1', compact && 'space-y-0.5')}>
      <div className="flex items-start justify-between gap-2 text-[11px]">
        <span className="flex min-w-0 items-start gap-1.5">
          {objective.completed ? (
            <CheckCircle2 className="mt-0.5 size-3.5 shrink-0 text-profit" aria-hidden />
          ) : (
            <Circle className="mt-0.5 size-3.5 shrink-0 text-text3" aria-hidden />
          )}
          <span className={cn('leading-snug', objective.completed ? 'text-text2' : 'text-text')}>
            {display.title}
          </span>
        </span>
        <span className={cn('num shrink-0 text-[10px]', objective.completed ? 'text-profit' : 'text-text2')}>
          {display.detail}
        </span>
      </div>
      <ProgressBar value={objective.completed ? 100 : display.percent} max={100} tone={tone} size="xs" />
    </div>
  )
}
