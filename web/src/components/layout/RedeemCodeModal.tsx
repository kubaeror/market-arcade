import { useState } from 'react'
import { CheckCircle2, Gift } from 'lucide-react'

import { isApiError, errorMessage } from '../../api/client'
import type { RedeemCodeResponse } from '../../api/types'
import { useRedeemCode } from '../../hooks/queries'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { Modal } from '../ui/Modal'
import { useToast } from '../ui/ToastContext'

export function RedeemCodeModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [code, setCode] = useState('')
  const [result, setResult] = useState<RedeemCodeResponse | null>(null)
  const [error, setError] = useState<unknown>(null)
  const redeem = useRedeemCode()
  const toast = useToast()

  useResetOnChange(open, () => {
    if (open) {
      setCode('')
      setResult(null)
      setError(null)
    }
  })

  const submit = () => {
    const trimmed = code.trim()
    if (!trimmed) {
      setError(new Error('Enter a voucher code first.'))
      return
    }
    setError(null)
    redeem.mutate(trimmed, {
      onSuccess: (data) => {
        setResult(data)
        toast.success(
          `${formatUsd(data.amount_cents)} credited to your ${data.wallet === 'market' ? 'Market' : 'Vault'} Balance.`,
          'Code redeemed',
        )
      },
      onError: (err) => {
        setError(err)
        if (isApiError(err)) {
          toast.error(err.message, 'Code not redeemed')
        }
      },
    })
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <Gift className="size-4 text-lavender" aria-hidden /> Redeem code
        </span>
      }
      description="Voucher codes credit the configured wallet in full — no fee. Codes are single-world and may be limited per profile."
      size="sm"
      footer={
        result ? (
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={redeem.isPending}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={submit}
              loading={redeem.isPending}
              disabled={!code.trim()}
            >
              Redeem
            </Button>
          </>
        )
      }
    >
      {result ? (
        <div className="space-y-4 text-center">
          <div className="mx-auto flex size-12 items-center justify-center rounded-full border border-profit/35 bg-profit/10 text-profit">
            <CheckCircle2 className="size-6" aria-hidden />
          </div>
          <div>
            <p className="font-display text-lg font-bold text-text">
              +{formatUsd(result.amount_cents)}
            </p>
            <p className="mt-1 text-xs text-text2">
              Credited to your{' '}
              <span className={result.wallet === 'market' ? 'text-lavender-dim' : 'text-lavender'}>
                {result.wallet === 'market' ? 'Market' : 'Vault'} Balance
              </span>
            </p>
          </div>
          <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-left text-xs">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Code</p>
              <p className="num mt-0.5 font-semibold text-text">{result.code}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Balance after</p>
              <p className="num mt-0.5 font-semibold text-text">{formatUsd(result.balance_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Net worth</p>
              <p className="num mt-0.5 text-text2">{formatUsd(result.net_worth_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Remaining uses</p>
              <p className="num mt-0.5 text-text2">{result.remaining_redemptions}</p>
            </div>
          </div>
          <Badge tone="lavender">Simulated funds — no real value</Badge>
        </div>
      ) : (
        <div className="space-y-3">
          <label className="block">
            <span className="mb-1.5 block text-xs font-medium text-text2">Voucher code</span>
            <input
              data-autofocus
              type="text"
              value={code}
              autoCapitalize="characters"
              autoComplete="off"
              spellCheck={false}
              placeholder="VAULT-XXXX-XXXX"
              onChange={(event) => setCode(event.target.value.toUpperCase())}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  submit()
                }
              }}
              className="num h-11 w-full rounded-control border border-line bg-bg px-3 text-sm tracking-[0.08em] text-text outline-none placeholder:text-text3 focus:border-lavender/60"
            />
          </label>
          <p className="text-[11px] leading-relaxed text-text3">
            Codes are validated server-side for existence, expiry, revocation, per-profile use and
            global redemption limits.
          </p>
          {error != null && <InlineError error={error} onRetry={submit} />}
          {isApiError(error) && error.code === 'already_redeemed' && (
            <p className="text-[11px] text-warn">This profile has already redeemed that code.</p>
          )}
          {isApiError(error) && error.code === 'expired' && (
            <p className="text-[11px] text-warn">That code expired at its real-world expiry time.</p>
          )}
          {isApiError(error) && error.code === 'limit_reached' && (
            <p className="text-[11px] text-warn">That code reached its global redemption limit.</p>
          )}
          {isApiError(error) && error.code === 'code_revoked' && (
            <p className="text-[11px] text-warn">That code was revoked by the operator.</p>
          )}
          {isApiError(error) && error.code === 'invalid' && (
            <p className="text-[11px] text-text3">Check the code for typos — codes look like VAULT-XXXX-XXXX.</p>
          )}
          {error != null && !isApiError(error) && (
            <p className="sr-only">{errorMessage(error)}</p>
          )}
        </div>
      )}
    </Modal>
  )
}
