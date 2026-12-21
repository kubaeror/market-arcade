import type {
  ScreenerCondition,
  ScreenerConfig,
} from '../../lib/screener'
import { SCREENER_FIELDS, SCREENER_OPERATORS } from '../../lib/screener'

export function newConditionId(): string {
  return `cond_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`
}

export function cloneConfig(config: ScreenerConfig): ScreenerConfig {
  return {
    logic: config.logic,
    columns: [...config.columns],
    conditions: config.conditions.map((condition) => ({ ...condition })),
  }
}

export function conditionSummary(condition: ScreenerCondition): string {
  const field = SCREENER_FIELDS.find((entry) => entry.id === condition.field)
  const op = SCREENER_OPERATORS.find((entry) => entry.id === condition.op)
  const unit = field?.unit ? ` ${field.unit}` : ''
  return `${field?.label ?? condition.field} ${op?.label ?? condition.op} ${condition.value}${unit}`
}