import { useCallback, useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Award, CheckCircle2, Info, Lock, ShieldCheck } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { itemSystemsApi } from '../../api/endpoints'
import type {
  CertificationPreviewResponse,
  CertificationResultResponse,
  InventoryItem,
} from '../../api/types'
import { cn } from '../../lib/cn'
import { formatRateBps, formatUsd } from '../../lib/format'
import { invalidateItemSystems } from '../../lib/invalidation'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { SkeletonRows } from '../ui/Skeleton'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

function unlockHint(preview: CertificationPreviewResponse): string {
  switch (preview.reason) {
    case 'provenance_ineligible':
      return 'Only rare, high-value unique instances qualify for Pedigree and Curator Certification.'
    case 'already_certified':
      return 'This instance already carries a one-time curator certificate.'
    case 'contact_locked':
      return 'Unlock Iris Chen in the Network to access the Collector Circle certification service.'
    case 'trust_too_low':
      return `Reach Iris Chen Trust L${preview.required_trust} (Collector Circle) — current Trust L${preview.trust_level}.`
    case 'certification_limit':
      return `Daily certification cap reached (${preview.daily_used}/${preview.daily_limit}). It resets on the next game day.`
    case 'insufficient_funds': {
      const shortfall = Math.max(0, preview.fee_cents - preview.vault_balance_cents)
      return `Vault Balance is ${formatUsd(shortfall)} short of the ${formatUsd(preview.fee_cents)} certification fee.`
    }
    default:
      return preview.can_certify ? 'Ready to certify.' : 'Certification is not available right now.'
  }
}

/**
 * Curator Certification (Iris Chen, Trust 3): previews deterministic tier,
 * score, premium and Vault Balance fee, explains unlock reasons, then executes
 * a one-time certificate and refreshes Pedigree/badges.
 */
export function CuratorCertifyModal({
  open,
  onClose,
  instance,
}: {
  open: boolean
  onClose: () => void
  instance: InventoryItem | null
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const instanceId = instance?.instance_id ?? instance?.id ?? ''
  const [preview, setPreview] = useState<CertificationPreviewResponse | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [loading, setLoading] = useState(false)
  const [reloadNonce, setReloadNonce] = useState(0)
  const [submitting, setSubmitting] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [success, setSuccess] = useState<CertificationResultResponse | null>(null)
  const seqRef = useRef(0)

  useEffect(() => {
    if (!open || !instanceId || success) {
      if (!open) {
        seqRef.current += 1
        setPreview(null)
        setPreviewError(null)
        setLoading(false)
        setExecuteError(null)
        setSuccess(null)
      }
      return
    }
    const seq = ++seqRef.current
    setLoading(true)
    setPreviewError(null)
    setExecuteError(null)
    itemSystemsApi
      .certifyPreview(instanceId)
      .then((data) => {
        if (seq === seqRef.current) {
          setPreview(data)
          setLoading(false)
        }
      })
      .catch((error: unknown) => {
        if (seq === seqRef.current) {
          setPreview(null)
          setPreviewError(error)
          setLoading(false)
        }
      })
    return () => {
      seqRef.current += 1
    }
  }, [open, instanceId, reloadNonce, success])

  const execute = useCallback(async () => {
    if (!preview || !preview.can_certify || submitting) {
      return
    }
    setSubmitting(true)
    setExecuteError(null)
    try {
      const result = await itemSystemsApi.certifyExecute(preview.instance_id)
      setSuccess(result)
      toast.success(
        result.message || `${result.certificate.tier} certificate issued for ${instance?.name ?? result.sku}.`,
        'Certified by Iris Chen',
      )
      invalidateItemSystems(queryClient)
    } catch (error) {
      setExecuteError(error)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Certification failed',
      )
      setReloadNonce((value) => value + 1)
    } finally {
      setSubmitting(false)
    }
  }, [instance?.name, preview, queryClient, submitting, toast])

  const hint = preview ? unlockHint(preview) : null

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        success ? (
          'Certificate issued'
        ) : (
          <span className="flex items-center gap-2">
            <Award className="size-4 text-lavender" aria-hidden /> Curator Certification
            <span className="text-[11px] font-normal text-text3">Iris Chen · Collector Circle</span>
          </span>
        )
      }
      description={
        success
          ? undefined
          : 'Deterministic evaluation of this instance by Iris Chen. One certificate per item, paid from Vault Balance, with a bounded valuation premium.'
      }
      size="md"
      footer={
        success ? (
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={submitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => void execute()}
              loading={submitting}
              disabled={!preview || !preview.can_certify || loading}
            >
              {preview
                ? `Certify · ${formatUsd(preview.fee_cents)}`
                : 'Certify instance'}
            </Button>
          </>
        )
      }
    >
      {success ? (
        <div className="space-y-4 text-center" data-testid="certify-success">
          <div className="mx-auto flex size-12 items-center justify-center rounded-full border border-profit/35 bg-profit/10 text-profit">
            <CheckCircle2 className="size-6" aria-hidden />
          </div>
          <div>
            <p className="font-display text-base font-bold text-text">
              {success.certificate.tier === 'masterwork'
                ? 'Masterwork'
                : success.certificate.tier === 'choice'
                  ? 'Curator Choice'
                  : 'Curator Verified'}
            </p>
            <p className="mt-1 text-xs text-text2">{success.message}</p>
          </div>
          <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-left text-xs sm:grid-cols-4">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Seal</p>
              <p className="num mt-0.5 font-semibold text-text">{success.certificate.id}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Premium</p>
              <p className="num mt-0.5 font-semibold text-profit">
                +{formatRateBps(success.certificate.premium_bps)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Fee charged</p>
              <p className="num mt-0.5 text-text">{formatUsd(success.fee_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Vault Balance after</p>
              <p className="num mt-0.5 text-lavender">
                {formatUsd(success.vault_balance_cents)}
              </p>
            </div>
          </div>
          <p className="text-[11px] text-text3">
            The certificate seal is appended to this instance&apos;s Pedigree timeline and displayed
            in inventory badges. {success.pedigree_entries} pedigree entr
            {success.pedigree_entries === 1 ? 'y' : 'ies'} now recorded.
          </p>
        </div>
      ) : (
        <div className="space-y-3">
          {instance && (
            <div className="flex items-center justify-between gap-2 rounded-card border border-line bg-bg/45 px-3 py-2">
              <div className="min-w-0">
                <p className="truncate text-xs font-semibold text-text">{instance.name}</p>
                <p className="num truncate text-[10px] text-text3">{instance.instance_id ?? instance.id}</p>
              </div>
              <Badge tone={instance.provenance_eligible ? 'lavender-dim' : 'neutral'}>
                <ShieldCheck className="size-3" aria-hidden />
                {instance.provenance_eligible ? 'Pedigree eligible' : 'Not eligible'}
              </Badge>
            </div>
          )}

          {loading && !preview ? (
            <SkeletonRows rows={6} />
          ) : previewError != null ? (
            <InlineError error={previewError} onRetry={() => setReloadNonce((value) => value + 1)} />
          ) : preview ? (
            <>
              <div
                className={cn(
                  'rounded-card border p-3',
                  preview.can_certify
                    ? 'border-lavender/25 bg-lavender/[0.035]'
                    : 'border-warn/30 bg-warn/[0.05]',
                )}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <span className="flex size-9 items-center justify-center rounded-xl border border-lavender/30 bg-lavender/10 text-lavender">
                      <Award className="size-4.5" aria-hidden />
                    </span>
                    <div>
                      <p className="font-display text-sm font-semibold text-text">
                        {preview.tier_label}
                      </p>
                      <p className="num text-[10px] text-text3">
                        Score {preview.score} · FVM {formatUsd(preview.fvm_cents)}
                      </p>
                    </div>
                  </div>
                  <Badge tone="profit">+{formatRateBps(preview.premium_bps)} premium</Badge>
                </div>
                <div className="mt-3 grid grid-cols-2 gap-x-4 gap-y-2 text-[11px] sm:grid-cols-4">
                  <div>
                    <p className="text-[10px] tracking-wide text-text3 uppercase">Fee</p>
                    <p className="num mt-0.5 font-semibold text-lavender">
                      {formatUsd(preview.fee_cents)}
                    </p>
                    <p className="num text-[10px] text-text3">
                      max({formatUsd(preview.fee_flat_cents)},{' '}
                      {formatUsd(preview.fee_percent_cents)}, min {formatUsd(preview.fee_min_cents)})
                    </p>
                  </div>
                  <div>
                    <p className="text-[10px] tracking-wide text-text3 uppercase">
                      Vault Balance after
                    </p>
                    <p
                      className={cn(
                        'num mt-0.5',
                        preview.vault_balance_cents - preview.fee_cents < 0
                          ? 'text-loss'
                          : 'text-text',
                      )}
                    >
                      {formatUsd(preview.vault_balance_cents - preview.fee_cents)}
                    </p>
                    <p className="num text-[10px] text-text3">
                      now {formatUsd(preview.vault_balance_cents)}
                    </p>
                  </div>
                  <div>
                    <p className="text-[10px] tracking-wide text-text3 uppercase">Daily cap</p>
                    <p className="num mt-0.5 text-text">
                      {preview.daily_used} / {preview.daily_limit} used
                    </p>
                  </div>
                  <div>
                    <p className="text-[10px] tracking-wide text-text3 uppercase">Iris access</p>
                    <p className="mt-0.5 inline-flex items-center gap-1 text-[11px] text-text2">
                      {preview.contact_unlocked && preview.trust_level >= preview.required_trust ? (
                        <>
                          <ShieldCheck className="size-3 text-profit" aria-hidden /> Trust L
                          {preview.trust_level}
                        </>
                      ) : (
                        <>
                          <Lock className="size-3 text-warn" aria-hidden /> Trust L
                          {preview.trust_level} / L{preview.required_trust}
                        </>
                      )}
                    </p>
                  </div>
                </div>
              </div>

              <div
                className={cn(
                  'flex items-start gap-2 rounded-card border p-3 text-xs',
                  preview.can_certify
                    ? 'border-line bg-bg/40 text-text2'
                    : 'border-warn/30 bg-warn/[0.05] text-warn',
                )}
                data-testid="certify-status"
              >
                {preview.can_certify ? (
                  <Info className="mt-0.5 size-4 shrink-0 text-lavender-dim" aria-hidden />
                ) : (
                  <Lock className="mt-0.5 size-4 shrink-0" aria-hidden />
                )}
                <div>
                  <p className="font-medium">{hint}</p>
                  {preview.can_certify && (
                    <p className="mt-1 text-[11px] text-text3">
                      The certificate is appended to Pedigree and adds a bounded collector premium
                      to FVM. The fee is paid from Vault Balance and is a non-refundable sink. A
                      premium does not guarantee a profitable resale.
                    </p>
                  )}
                </div>
              </div>
            </>
          ) : null}

          {executeError != null && (
            <p
              role="alert"
              className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
            >
              {isApiError(executeError)
                ? `${executeError.code}: ${executeError.message}`
                : errorMessage(executeError)}
            </p>
          )}
        </div>
      )}
    </Modal>
  )
}
