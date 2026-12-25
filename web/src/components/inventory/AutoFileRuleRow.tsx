import { ArrowDown, ArrowUp, Power, Trash2 } from 'lucide-react'

import type { AutoFileRule } from '../../api/types'
import { cn } from '../../lib/cn'
import { conditionSummary } from '../../lib/autoFile'
import { Badge } from '../ui/Badge'

export function AutoFileRuleRow({
  rule,
  index,
  total,
  lockerLabel,
  busyRuleId,
  onToggle,
  onReorder,
  onDelete,
}: {
  rule: AutoFileRule
  index: number
  total: number
  lockerLabel: string
  busyRuleId: string | null
  onToggle: (rule: AutoFileRule, update: { enabled?: boolean }) => void
  onReorder: (index: number, direction: -1 | 1) => void
  onDelete: (rule: AutoFileRule) => void
}) {
  return (
      <li
                    className={cn(
                      'rounded-card border p-2.5',
                      rule.enabled
                        ? 'border-line bg-bg/40'
                        : 'border-line/60 bg-bg/25 opacity-75',
                    )}
                  >
                    <div className="flex items-start gap-2.5">
                      <span className="num flex size-6 shrink-0 items-center justify-center rounded-md border border-line bg-raised text-[10px] text-text3">
                        {index + 1}
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="text-xs font-semibold text-text">
                            {rule.name?.trim() || `Rule ${index + 1}`}
                          </span>
                          <Badge tone={rule.enabled ? 'profit' : 'neutral'} className="px-1.5 py-0 text-micro">
                            {rule.enabled ? 'Enabled' : 'Disabled'}
                          </Badge>
                          <Badge tone="lavender" className="px-1.5 py-0 text-micro">
                            → {lockerLabel}
                          </Badge>
                        </div>
                        <p className="mt-1 text-[11px] leading-snug text-text2">
                          {conditionSummary(rule.conditions)}
                        </p>
                      </div>
                      <div className="flex shrink-0 items-center gap-0.5">
                        <button
                          type="button"
                          onClick={() =>
                            void onToggle(rule, { enabled: !rule.enabled })
                          }
                          disabled={busyRuleId === rule.id}
                          aria-label={rule.enabled ? `Disable rule ${index + 1}` : `Enable rule ${index + 1}`}
                          title={rule.enabled ? 'Disable rule' : 'Enable rule'}
                          className={cn(
                            'flex size-7 items-center justify-center rounded-lg border transition-colors disabled:opacity-40',
                            rule.enabled
                              ? 'border-profit/35 bg-profit/10 text-profit'
                              : 'border-line bg-bg/50 text-text3 hover:text-text',
                          )}
                        >
                          <Power className="size-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => void onReorder(index, -1)}
                          disabled={index === 0 || busyRuleId !== null}
                          aria-label={`Move rule ${index + 1} up`}
                          title="Higher priority"
                          className="flex size-7 items-center justify-center rounded-lg text-text3 hover:bg-white/8 hover:text-text disabled:opacity-30"
                        >
                          <ArrowUp className="size-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => void onReorder(index, 1)}
                          disabled={index === total - 1 || busyRuleId !== null}
                          aria-label={`Move rule ${index + 1} down`}
                          title="Lower priority"
                          className="flex size-7 items-center justify-center rounded-lg text-text3 hover:bg-white/8 hover:text-text disabled:opacity-30"
                        >
                          <ArrowDown className="size-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => void onDelete(rule)}
                          disabled={busyRuleId === rule.id}
                          aria-label={`Delete rule ${index + 1}`}
                          title="Delete rule"
                          className="flex size-7 items-center justify-center rounded-lg text-text3 hover:bg-loss/12 hover:text-loss disabled:opacity-40"
                        >
                          <Trash2 className="size-3.5" />
                        </button>
                      </div>
                    </div>
                  </li>
  )
}
