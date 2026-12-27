import { useMemo, useState } from 'react'
import { Crosshair, Pause, Pencil, Play, Plus, Trash2 } from 'lucide-react'

import { formatApiError } from '../../api/client'
import type { AutoBuyRule } from '../../api/types'
import {
  useAutoBuyRules,
  useCreateAutoBuyRule,
  useDeleteAutoBuyRule,
  useToggleAutoBuyRule,
  useUpdateAutoBuyRule,
} from '../../hooks/autoBuyQueries'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import {
  EMPTY_AUTO_BUY_FORM,
  autoBuyStatusLabel,
  buildAutoBuyRequest,
  ruleToAutoBuyForm,
  type AutoBuyFormState,
} from '../../lib/autoBuy'
import { editionText, patternTierLabel, wearText } from '../../lib/enumLabels'
import { formatCountdown, formatFloatMicro, formatPercentBps, formatQty, formatUsd, formatWorldTime } from '../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import { Badge, type BadgeTone } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Drawer } from '../ui/Drawer'
import { EmptyState, ErrorState } from '../ui/States'
import { SkeletonRows } from '../ui/Skeleton'
import { useToast } from '../ui/ToastContext'
import { AutoBuyRuleForm } from './AutoBuyRuleForm'

function statusTone(status: string): BadgeTone {
  switch (status) {
    case 'active':
      return 'profit'
    case 'paused':
      return 'warn'
    case 'expired':
    case 'filled':
    case 'budget_exhausted':
      return 'neutral'
    default:
      return 'neutral'
  }
}

function predicateSummary(rule: AutoBuyRule, names?: SkuNameSource): string[] {
  const parts: string[] = []
  if (rule.wear) parts.push(`Wear ${wearText(rule.wear)}`)
  if (rule.edition) parts.push(`Edition ${editionText(rule.edition)}`)
  if (rule.pattern_tier) parts.push(`Pattern ${patternTierLabel(rule.pattern_tier) ?? rule.pattern_tier}`)
  if (rule.phase) parts.push(`Phase ${rule.phase}`)
  if (rule.float_min_micro != null || rule.float_max_micro != null) {
    const min = rule.float_min_micro != null ? formatFloatMicro(rule.float_min_micro) : '0.0000'
    const max = rule.float_max_micro != null ? formatFloatMicro(rule.float_max_micro) : '1.0000'
    parts.push(`Float ${min}–${max}`)
  }
  if (rule.float_percentile_max_bps != null) {
    parts.push(
      `Top ${formatPercentBps(rule.float_percentile_max_bps, { signed: false, decimals: 1 })} float`,
    )
  }
  if (rule.min_stickers != null || rule.max_stickers != null) {
    parts.push(
      `Stickers ${rule.min_stickers ?? 0}–${rule.max_stickers ?? 4}`,
    )
  }
  if (rule.required_sticker_sku) {
    parts.push(`Sticker ${resolveSkuName(rule.required_sticker_sku, names)}`)
  }
  if (rule.certified_only) parts.push('Certified')
  if (rule.featured_only) parts.push('Featured')
  if (rule.crafted_only) parts.push('Crafted')
  return parts
}

function RuleCard({
  rule,
  names,
  busy,
  onToggle,
  onEdit,
  onDelete,
}: {
  rule: AutoBuyRule
  names?: SkuNameSource
  busy: boolean
  onToggle: (rule: AutoBuyRule) => void
  onEdit: (rule: AutoBuyRule) => void
  onDelete: (rule: AutoBuyRule) => void
}) {
  const exhausted =
    rule.status === 'expired' ||
    rule.status === 'filled' ||
    rule.status === 'budget_exhausted'
  const predicates = predicateSummary(rule, names)
  const latestTrigger = rule.triggers.at(-1)
  const canResume = rule.status === 'paused' || (rule.enabled && !exhausted)
  return (
    <article
      className="rounded-card border border-line bg-canvas/35 p-3"
      aria-label={`Auto-buy rule ${rule.label}`}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate font-display text-sm font-semibold text-text">
              {rule.target_name || rule.label}
            </h3>
            <Badge tone={statusTone(rule.status)} dot>
              {autoBuyStatusLabel(rule.status)}
            </Badge>
          </div>
          <p className="mt-0.5 text-micro text-text2">
            {rule.label}
            {rule.base_id ? ' · all variants of this base' : ' · exact SKU'}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          <Button
            variant="secondary"
            size="sm"
            disabled={busy || (rule.enabled ? false : !canResume)}
            loading={busy}
            onClick={() => onToggle(rule)}
            leftIcon={
              rule.enabled ? (
                <Pause className="size-3" aria-hidden />
              ) : (
                <Play className="size-3" aria-hidden />
              )
            }
            aria-label={rule.enabled ? `Pause ${rule.label}` : `Resume ${rule.label}`}
            title={
              !rule.enabled && exhausted
                ? 'Raise the rule limits or expiry before resuming'
                : undefined
            }
          >
            {rule.enabled ? 'Pause' : 'Resume'}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() => onEdit(rule)}
            leftIcon={<Pencil className="size-3" aria-hidden />}
            aria-label={`Edit ${rule.label}`}
          >
            Edit
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() => onDelete(rule)}
            leftIcon={<Trash2 className="size-3" aria-hidden />}
            aria-label={`Delete ${rule.label}`}
          >
            Delete
          </Button>
        </div>
      </div>

      <dl className="mt-2.5 grid grid-cols-2 gap-1.5 text-micro sm:grid-cols-4">
        <div>
          <dt className="text-text3">Max ask</dt>
          <dd className="num font-semibold text-text">{formatUsd(rule.max_unit_price_cents)}</dd>
        </div>
        <div>
          <dt className="text-text3">Remaining budget</dt>
          <dd className="num font-semibold text-text">
            {formatUsd(rule.remaining_budget_cents)}
            <span className="font-normal text-text3"> / {formatUsd(rule.budget_cents)}</span>
          </dd>
        </div>
        <div>
          <dt className="text-text3">Quantity</dt>
          <dd className="num font-semibold text-text">
            {formatQty(rule.filled_qty)} / {formatQty(rule.total_qty)}
          </dd>
        </div>
        <div>
          <dt className="text-text3">Triggers</dt>
          <dd className="num font-semibold text-text">{formatQty(rule.trigger_count)}</dd>
        </div>
      </dl>

      <div className="mt-2 flex flex-wrap items-center gap-1.5 text-micro text-text3">
        {rule.min_discount_bps != null && (
          <Badge tone="lavender">Min discount {rule.min_discount_bps / 100}%</Badge>
        )}
        <Badge tone="outline">Qty/fill {formatQty(rule.max_qty_per_fill)}</Badge>
        {rule.cooldown_ms > 0 && (
          <Badge tone="outline">Cooldown {formatCountdown(rule.cooldown_ms)}</Badge>
        )}
        {rule.expires_at_ms != null && (
          <Badge tone="outline">Expires {formatWorldTime(rule.expires_at_ms)}</Badge>
        )}
      </div>
      {predicates.length > 0 && (
        <p className="mt-1.5 text-micro leading-relaxed text-text3">
          Predicates: {predicates.join(' · ')}
        </p>
      )}
      {latestTrigger && (
        <p className="num mt-1.5 text-micro text-text2">
          Last buy {formatWorldTime(latestTrigger.at_ms)} · {formatQty(latestTrigger.qty)}u @{' '}
          {formatUsd(latestTrigger.unit_price_cents)} ({formatUsd(latestTrigger.gross_cents)})
        </p>
      )}
    </article>
  )
}

export function AutoBuyRulesDrawer({
  open,
  onClose,
  presetSku,
  presetName,
}: {
  open: boolean
  onClose: () => void
  presetSku?: string
  presetName?: string
}) {
  const toast = useToast()
  const query = useAutoBuyRules(open)
  const createRule = useCreateAutoBuyRule()
  const updateRule = useUpdateAutoBuyRule()
  const toggleRule = useToggleAutoBuyRule()
  const deleteRule = useDeleteAutoBuyRule()
  const rules = useMemo(() => query.data?.items ?? [], [query.data?.items])
  const worldTimeMs = query.data?.world_time_ms ?? 0
  const ruleSkus = useMemo(
    () => [
      ...rules
        .map((rule) => rule.required_sticker_sku)
        .filter((sku): sku is string => Boolean(sku)),
      ...(presetSku ? [presetSku] : []),
    ],
    [rules, presetSku],
  )
  const skuNames = useCatalogNames(ruleSkus)
  const [showForm, setShowForm] = useState(false)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [form, setForm] = useState<AutoBuyFormState>(EMPTY_AUTO_BUY_FORM)
  const [formError, setFormError] = useState<string | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<AutoBuyRule | null>(null)
  const submitting = createRule.isPending || updateRule.isPending

  useResetOnChange(`${open}|${presetSku ?? ''}|${presetName ?? ''}|${presetSku ? (skuNames.get(presetSku) ?? '') : ''}`, () => {
    setShowForm(Boolean(open && presetSku))
    setEditingId(null)
    setFormError(null)
    setBusyId(null)
    setDeleteTarget(null)
    if (presetSku) {
      setForm({
        ...EMPTY_AUTO_BUY_FORM,
        selectorMode: 'sku',
        sku: presetSku,
        targetLabel: presetName || skuNames.get(presetSku) || 'Loading target…',
      })
    } else {
      setForm(EMPTY_AUTO_BUY_FORM)
    }
  })

  const startCreate = () => {
    setEditingId(null)
    setForm(EMPTY_AUTO_BUY_FORM)
    setFormError(null)
    setShowForm(true)
  }

  const startEdit = (rule: AutoBuyRule) => {
    setEditingId(rule.id)
    setForm(ruleToAutoBuyForm(rule, worldTimeMs))
    setFormError(null)
    setShowForm(true)
  }

  const submitForm = async () => {
    if (submitting) {
      return
    }
    const { request, error } = buildAutoBuyRequest(form, worldTimeMs)
    if (!request) {
      setFormError(error ?? 'Check the rule fields.')
      return
    }
    setFormError(null)
    try {
      if (editingId) {
        await updateRule.mutateAsync({ id: editingId, body: request })
        toast.success('Auto-buy rule updated.', 'Sniper rules')
      } else {
        await createRule.mutateAsync(request)
        toast.success('Auto-buy rule created. It runs on the next tick.', 'Sniper rules')
      }
      setShowForm(false)
      setEditingId(null)
      setForm(EMPTY_AUTO_BUY_FORM)
    } catch (err) {
      setFormError(formatApiError(err))
    }
  }

  const toggle = async (rule: AutoBuyRule) => {
    if (busyId) {
      return
    }
    setBusyId(rule.id)
    try {
      const result = await toggleRule.mutateAsync({ id: rule.id })
      toast.success(
        result.rule?.enabled ? 'Rule resumed.' : 'Rule paused.',
        'Sniper rules',
      )
    } catch (err) {
      toast.error(
        formatApiError(err),
        'Could not update rule',
      )
    } finally {
      setBusyId(null)
    }
  }

  const confirmDelete = async () => {
    if (!deleteTarget || busyId) {
      return
    }
    const target = deleteTarget
    setBusyId(target.id)
    try {
      await deleteRule.mutateAsync(target.id)
      toast.success('Rule deleted.', 'Sniper rules')
      setDeleteTarget(null)
      if (editingId === target.id) {
        setShowForm(false)
        setEditingId(null)
      }
    } catch (err) {
      toast.error(
        formatApiError(err),
        'Could not delete rule',
      )
      setDeleteTarget(null)
    } finally {
      setBusyId(null)
    }
  }

  return (
    <>
      <Drawer
        open={open}
        onClose={onClose}
        width="lg"
        title={
          <span className="flex items-center gap-2">
            <Crosshair className="size-4 text-lavender" aria-hidden /> Auto-Buy (Sniper) Rules
          </span>
        }
        subtitle="Deterministic Market sniper rules: predicates, max price, budget, quantity, cooldown and expiry. Only actionable Market asks are eligible."
        footer={
          <div className="flex items-center justify-between gap-2">
            <span className="text-micro text-text3">
              {rules.length} / 20 rule{rules.length === 1 ? '' : 's'}
            </span>
            <div className="flex gap-2">
              <Button variant="ghost" size="sm" onClick={onClose}>
                Close
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={rules.length >= 20}
                onClick={startCreate}
                leftIcon={<Plus className="size-3.5" aria-hidden />}
              >
                New rule
              </Button>
            </div>
          </div>
        }
      >
        <div className="space-y-4">
          {showForm && (
            <AutoBuyRuleForm
              form={form}
              formError={formError}
              submitting={submitting}
              editing={Boolean(editingId)}
              onChange={setForm}
              onCancel={() => {
                setShowForm(false)
                setEditingId(null)
                setFormError(null)
              }}
              onSubmit={() => void submitForm()}
            />
          )}

          {query.isLoading && !query.data ? (
            <SkeletonRows rows={4} label="Loading auto-buy rules…" />
          ) : query.isError && !query.data ? (
            <ErrorState
              error={query.error}
              title="Could not load auto-buy rules"
              onRetry={() => void query.refetch()}
              compact
            />
          ) : rules.length === 0 ? (
            <EmptyState
              icon={<Crosshair className="size-5" />}
              title="No sniper rules yet"
              description="Create a rule to automatically buy matching Market asks within your price, budget, quantity and time limits."
              action={
                <Button
                  variant="primary"
                  size="sm"
                  onClick={startCreate}
                  leftIcon={<Plus className="size-3.5" aria-hidden />}
                >
                  Create your first rule
                </Button>
              }
            />
          ) : (
            <div className="space-y-2.5">
              {rules.map((rule) => (
                <RuleCard
                  key={rule.id}
                  rule={rule}
                  names={skuNames}
                  busy={busyId === rule.id}
                  onToggle={(target) => void toggle(target)}
                  onEdit={startEdit}
                  onDelete={setDeleteTarget}
                />
              ))}
            </div>
          )}
        </div>
      </Drawer>

      <ConfirmDialog
        open={deleteTarget != null}
        onClose={() => setDeleteTarget(null)}
        onConfirm={() => void confirmDelete()}
        title="Delete auto-buy rule?"
        description={
          deleteTarget
            ? `“${deleteTarget.label}” for ${deleteTarget.target_name || 'this target'} will stop immediately. Existing buys and inventory are unchanged.`
            : undefined
        }
        confirmLabel="Delete rule"
        cancelLabel="Keep rule"
        variant="danger"
        loading={busyId != null && busyId === deleteTarget?.id}
      />
    </>
  )
}
