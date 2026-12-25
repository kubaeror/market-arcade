import { Plus } from 'lucide-react'

import type { AutoFileRule } from '../../api/types'
import { Button } from '../ui/Button'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { AutoFileRuleRow } from './AutoFileRuleRow'

export function AutoFileRulesList({
  rules,
  isLoading,
  isError,
  error,
  onRetry,
  onCreateFirst,
  lockerLabel,
  busyRuleId,
  onToggle,
  onReorder,
  onDelete,
}: {
  rules: AutoFileRule[]
  isLoading: boolean
  isError: boolean
  error: unknown
  onRetry: () => void
  onCreateFirst: () => void
  lockerLabel: (id: string | null | undefined) => string
  busyRuleId: string | null
  onToggle: (rule: AutoFileRule, update: { enabled?: boolean }) => Promise<void>
  onReorder: (index: number, direction: -1 | 1) => Promise<void>
  onDelete: (rule: AutoFileRule) => Promise<void>
}) {
  return (
    <>
          {isLoading ? (
            <SkeletonRows rows={4} label="Loading auto-file rules…" />
          ) : isError ? (
            <ErrorState
              error={error}
              title="Could not load auto-file rules"
              onRetry={onRetry}
              compact
            />
          ) : rules.length === 0 ? (
            <div className="rounded-panel border border-dashed border-line-strong bg-surface/50 px-5 py-8 text-center">
              <p className="font-display text-sm font-semibold text-text">No auto-file rules yet</p>
              <p className="mx-auto mt-1 max-w-md text-xs leading-relaxed text-text2">
                Create a rule to route new purchases, container pulls, trade-up results and armory
                redemptions into the right locker automatically. Without a match, items stay on Main
                Shelf.
              </p>
              <Button
                variant="primary"
                size="sm"
                className="mt-3"
                onClick={onCreateFirst}
                leftIcon={<Plus className="size-3.5" />}
              >
                Create first rule
              </Button>
            </div>
          ) : (
            <ol className="space-y-2">
              {rules.map((rule, index) => (
                <AutoFileRuleRow
                  key={rule.id}
                  rule={rule}
                  index={index}
                  total={rules.length}
                  lockerLabel={lockerLabel(rule.locker_id)}
                  busyRuleId={busyRuleId}
                  onToggle={(target, update) => void onToggle(target, update)}
                  onReorder={(targetIndex, direction) => void onReorder(targetIndex, direction)}
                  onDelete={(target) => void onDelete(target)}
                />
              ))}
            </ol>
          )}
    </>
  )
}
