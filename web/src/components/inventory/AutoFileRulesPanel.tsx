import { useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ListChecks, Plus, Sparkles } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { inventoryApi } from '../../api/endpoints'
import type {
  ApplyRulesResponse,
  AutoFileRule,
  Category,
  InventoryItem,
  InventoryLockerSummary,
} from '../../api/types'
import { useAutoFileRules } from '../../hooks/inventoryQueries'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import {
  buildRuleInputFromForm,
  EMPTY_AUTO_FILE_FORM,
  type AutoFileFormState,
} from '../../lib/autoFile'
import { invalidateInventoryState } from '../../lib/invalidation'
import { Button } from '../ui/Button'
import { Drawer } from '../ui/Drawer'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ApplyRulesPreviewModal } from './ApplyRulesPreviewModal'
import { AutoFileRulesList } from './AutoFileRulesList'
import { AutoFileRuleForm } from './AutoFileRuleForm'

/**
 * Auto-file rules panel: ordered first-match rules that route new
 * acquisitions into a locker, with add form, enable toggle, reorder, delete
 * and a dry-run "Apply rules now" preview/confirm.
 */
export function AutoFileRulesPanel({
  open,
  onClose,
  categories,
  lockers,
  inventoryItems,
}: {
  open: boolean
  onClose: () => void
  categories: Category[]
  lockers: InventoryLockerSummary[]
  inventoryItems: InventoryItem[]
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const rulesQuery = useAutoFileRules(open)
  const rules = useMemo(() => rulesQuery.data?.rules ?? [], [rulesQuery.data?.rules])
  const [busyRuleId, setBusyRuleId] = useState<string | null>(null)
  const [showForm, setShowForm] = useState(false)
  const [form, setForm] = useState<AutoFileFormState>(EMPTY_AUTO_FILE_FORM)
  const [formError, setFormError] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)
  const [applyPreview, setApplyPreview] = useState<ApplyRulesResponse | null>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [applying, setApplying] = useState(false)
  const [applyError, setApplyError] = useState<unknown>(null)

  useResetOnChange(open, () => {
    if (!open) {
      setShowForm(false)
      setForm(EMPTY_AUTO_FILE_FORM)
      setFormError(null)
      setApplyPreview(null)
      setApplyError(null)
    }
  })

  const lockerName = (id: string | null | undefined) => {
    if (!id) {
      return 'Main Shelf'
    }
    return lockers.find((locker) => locker.id === id)?.name ?? id
  }

  const skuNames = useMemo(() => {
    const map = new Map<string, string>()
    for (const item of inventoryItems) {
      if (!map.has(item.sku)) {
        map.set(item.sku, item.name)
      }
    }
    return map
  }, [inventoryItems])

  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: ['inventory'] })
    invalidateInventoryState(queryClient)
  }

  const openNewRule = () => {
    setForm({
      ...EMPTY_AUTO_FILE_FORM,
      lockerId: lockers.find((locker) => locker.is_main)?.id ?? lockers[0]?.id ?? '',
    })
    setFormError(null)
    setShowForm(true)
  }

  const createRule = async () => {
    const { input, error } = buildRuleInputFromForm(form)
    if (!input) {
      setFormError(error)
      return
    }
    setCreating(true)
    setFormError(null)
    try {
      await inventoryApi.createRule(input)
      toast.success('New auto-file rule added to the bottom of the priority list.', 'Rule created')
      setShowForm(false)
      setForm(EMPTY_AUTO_FILE_FORM)
      refresh()
    } catch (err) {
      setFormError(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
      )
    } finally {
      setCreating(false)
    }
  }

  const updateRule = async (rule: AutoFileRule, update: { enabled?: boolean }) => {
    if (busyRuleId) {
      return
    }
    setBusyRuleId(rule.id)
    try {
      await inventoryApi.updateRule(rule.id, update)
      toast.success(
        update.enabled === undefined
          ? 'Rule updated.'
          : update.enabled
            ? `Rule enabled — first match wins.`
            : 'Rule disabled.',
        'Auto-file rules',
      )
      refresh()
    } catch (err) {
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Rule update failed',
      )
    } finally {
      setBusyRuleId(null)
    }
  }

  const reorder = async (index: number, direction: -1 | 1) => {
    const target = index + direction
    if (busyRuleId || target < 0 || target >= rules.length) {
      return
    }
    const nextIds = rules.map((rule) => rule.id)
    const [moved] = nextIds.splice(index, 1)
    nextIds.splice(target, 0, moved)
    setBusyRuleId(rules[index].id)
    try {
      await inventoryApi.reorderRules(nextIds)
      refresh()
    } catch (err) {
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Could not reorder rules',
      )
    } finally {
      setBusyRuleId(null)
    }
  }

  const deleteRule = async (rule: AutoFileRule) => {
    if (busyRuleId) {
      return
    }
    setBusyRuleId(rule.id)
    try {
      await inventoryApi.deleteRule(rule.id)
      toast.success('Rule removed.', 'Auto-file rules')
      refresh()
    } catch (err) {
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Could not delete rule',
      )
    } finally {
      setBusyRuleId(null)
    }
  }

  const previewApply = async () => {
    if (previewLoading) {
      return
    }
    setPreviewLoading(true)
    setApplyError(null)
    try {
      const result = await inventoryApi.applyRules(true)
      setApplyPreview(result)
    } catch (err) {
      setApplyError(err)
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Rules preview failed',
      )
    } finally {
      setPreviewLoading(false)
    }
  }

  const confirmApply = async () => {
    if (applying) {
      return
    }
    setApplying(true)
    try {
      const result = await inventoryApi.applyRules(false)
      toast.success(
        `Moved ${result.moved_instances} instance(s) and ${result.moved_stacks} stack(s) using your ordered rules.`,
        'Rules applied',
      )
      setApplyPreview(null)
      refresh()
    } catch (err) {
      setApplyError(err)
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Could not apply rules',
      )
    } finally {
      setApplying(false)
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
            <ListChecks className="size-4 text-lavender" aria-hidden /> Auto-file rules
          </span>
        }
        subtitle="New acquisitions are auto-filed by the first enabled matching rule (AND conditions); no match leaves items on Main Shelf."
        footer={
          <div className="flex flex-wrap items-center justify-between gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void previewApply()}
              loading={previewLoading}
              leftIcon={<Sparkles className="size-3.5" />}
            >
              Preview apply rules now
            </Button>
            <Button variant="primary" size="sm" onClick={onClose}>
              Done
            </Button>
          </div>
        }
      >
        <div className="space-y-4">
          {applyError != null && !applyPreview && <InlineError error={applyError} />}

          <div className="flex items-center justify-between gap-2">
            <h3 className="micro-label text-text3">
              Priority order · {rules.length} rule{rules.length === 1 ? '' : 's'}
            </h3>
            <Button
              variant="secondary"
              size="sm"
              onClick={openNewRule}
              leftIcon={<Plus className="size-3.5" />}
            >
              New rule
            </Button>
          </div>

          {showForm && (
            <AutoFileRuleForm
              form={form}
              formError={formError}
              creating={creating}
              categories={categories}
              lockers={lockers}
              onChange={(next) => setForm(next)}
              onCancel={() => {
                setShowForm(false)
                setFormError(null)
              }}
              onCreate={() => void createRule()}
            />
          )}

          <AutoFileRulesList
            rules={rules}
            isLoading={rulesQuery.isLoading && !rulesQuery.data}
            isError={rulesQuery.isError}
            error={rulesQuery.error}
            onRetry={() => void rulesQuery.refetch()}
            onCreateFirst={openNewRule}
            lockerLabel={(id) => lockerName(id)}
            busyRuleId={busyRuleId}
            onToggle={updateRule}
            onReorder={reorder}
            onDelete={deleteRule}
          />
        </div>
      </Drawer>

      <ApplyRulesPreviewModal
        preview={applyPreview}
        applyError={applyError}
        applying={applying}
        lockerName={lockerName}
        skuNames={skuNames}
        onClose={() => setApplyPreview(null)}
        onConfirm={() => void confirmApply()}
      />
    </>
  )
}