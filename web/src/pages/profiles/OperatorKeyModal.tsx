import { useState } from 'react'

import { useResetOnChange } from '../../hooks/useResetOnChange'
import { Button } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'

export function OperatorKeyModal({
  open,
  onClose,
  onStore,
}: {
  open: boolean
  onClose: () => void
  onStore: (key: string, rememberInTab: boolean) => void
}) {
  const [key, setKey] = useState('')
  const [rememberInTab, setRememberInTab] = useState(false)

  useResetOnChange(open, () => {
    if (open) {
      setKey('')
      setRememberInTab(false)
    }
  })

  const submit = () => {
    const trimmed = key.trim()
    if (!trimmed) {
      return
    }
    onStore(trimmed, rememberInTab)
    setKey('')
    setRememberInTab(false)
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Operator access"
      description="Keep the operator bearer key in memory for the Control Center. Optionally remember it in sessionStorage for this tab; it is never stored in localStorage."
      size="sm"
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" disabled={!key.trim()} onClick={submit}>
            Open Control Center
          </Button>
        </>
      }
    >
      <label className="block">
        <span className="mb-1.5 block text-xs font-medium text-text2">Operator key</span>
        <input
          data-autofocus
          type="password"
          value={key}
          autoComplete="off"
          placeholder="Bearer token"
          onChange={(event) => setKey(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              submit()
            }
          }}
          className="num h-10 w-full rounded-control border border-line bg-bg px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-lavender/60"
        />
      </label>
      <label className="mt-3 flex items-start gap-2 text-xs leading-relaxed text-text2">
        <input
          type="checkbox"
          checked={rememberInTab}
          onChange={(event) => setRememberInTab(event.target.checked)}
          className="mt-0.5 size-3.5 accent-lavender"
        />
        <span>Remember in this tab (sessionStorage; cleared when the tab closes)</span>
      </label>
    </Modal>
  )
}
