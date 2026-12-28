import { useMemo, useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { formatApiError } from '../../api/client'
import { marketApi } from '../../api/endpoints'
import type { MarketOrderProfile, OrderSide } from '../../api/types'
import { useMe } from '../../hooks/queries'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { parsePositiveInt } from './ticket/validation'

let rfqKeySerial = 0

function newRfqKey(prefix: string): string {
  rfqKeySerial += 1
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `${prefix}-${crypto.randomUUID()}`
  }
  return `${prefix}-${rfqKeySerial}`
}

export function RfqPanel({
  sku,
  profile,
}: {
  sku: string
  profile: MarketOrderProfile
}) {
  const queryClient = useQueryClient()
  const meQuery = useMe(profile.rfq_enabled)
  const authenticated = Boolean(meQuery.data?.id)
  const [side, setSide] = useState<OrderSide>('buy')
  const [qty, setQty] = useState('1')
  const [price, setPrice] = useState('')
  const [formError, setFormError] = useState<string | null>(null)
  const [activeRequestId, setActiveRequestId] = useState<string | null>(null)
  const [quotePrice, setQuotePrice] = useState('')
  const [quoteQty, setQuoteQty] = useState('')

  const viewQuery = useQuery({
    queryKey: ['market', 'rfq'],
    queryFn: marketApi.rfq,
    enabled: profile.rfq_enabled && authenticated,
    retry: false,
  })

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ['market', 'rfq'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'detail'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'trades'] })
    void queryClient.invalidateQueries({ queryKey: ['tape'] })
  }

  const createRequest = useMutation({
    mutationFn: (body: {
      sku: string
      side: OrderSide
      qty: number
      price_cents: number
      client_request_id: string
    }) => marketApi.createRfqRequest(body, body.client_request_id),
    onSuccess: () => {
      setPrice('')
      setFormError(null)
      invalidate()
    },
  })
  const cancelRequest = useMutation({
    mutationFn: (id: string) => marketApi.cancelRfqRequest(id),
    onSuccess: invalidate,
  })
  const submitQuote = useMutation({
    mutationFn: (args: {
      id: string
      price_cents: number
      qty: number
      client_quote_id: string
    }) =>
      marketApi.submitRfqQuote(
        args.id,
        {
          price_cents: args.price_cents,
          qty: args.qty,
          client_quote_id: args.client_quote_id,
        },
        args.client_quote_id,
      ),
    onSuccess: () => {
      setActiveRequestId(null)
      setQuotePrice('')
      setQuoteQty('')
      invalidate()
    },
  })
  const cancelQuote = useMutation({
    mutationFn: (id: string) => marketApi.cancelRfqQuote(id),
    onSuccess: invalidate,
  })
  const acceptQuote = useMutation({
    mutationFn: (id: string) => marketApi.acceptRfqQuote(id, newRfqKey('rfq-accept')),
    onSuccess: invalidate,
  })

  const view = viewQuery.data
  const requests = useMemo(() => view?.requests ?? [], [view])
  const quotes = view?.quotes ?? []
  const trades = view?.trades ?? []
  const activeRequest = requests.find((request) => request.id === activeRequestId) ?? null
  const requestMine = new Set(requests.filter((request) => request.mine).map((request) => request.id))

  if (!profile.rfq_enabled || !authenticated) {
    return null
  }

  const submitRequest = () => {
    const parsedQty = parsePositiveInt(qty)
    const parsedPrice = parseUsdToCents(price)
    if (parsedQty == null) {
      setFormError('Enter a whole RFQ quantity of at least 1.')
      return
    }
    if (parsedPrice == null) {
      setFormError('Enter an RFQ limit price greater than $0.00.')
      return
    }
    setFormError(null)
    const clientRequestId = newRfqKey('rfq-req')
    createRequest.mutate({
      sku,
      side,
      qty: parsedQty,
      price_cents: parsedPrice,
      client_request_id: clientRequestId,
    })
  }

  const submitProviderQuote = () => {
    if (!activeRequest) {
      return
    }
    const parsedQty = quoteQty.trim() ? parsePositiveInt(quoteQty) : activeRequest.qty
    const parsedPrice = parseUsdToCents(quotePrice)
    if (parsedQty == null || parsedPrice == null) {
      setFormError('Enter a valid quote price and quantity.')
      return
    }
    setFormError(null)
    submitQuote.mutate({
      id: activeRequest.id,
      price_cents: parsedPrice,
      qty: parsedQty,
      client_quote_id: newRfqKey('rfq-quote'),
    })
  }

  const mutationError =
    createRequest.error ??
    cancelRequest.error ??
    submitQuote.error ??
    cancelQuote.error ??
    acceptQuote.error

  return (
    <section
      className="rounded-panel border border-line bg-surface p-4 shadow-card"
      aria-label="RFQ dark pool"
      data-testid="rfq-panel"
    >
      <div className="mb-3 flex items-center justify-between gap-2">
        <div>
          <h2 className="text-sm font-semibold tracking-tight text-text">RFQ dark pool</h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Private block quotes for {sku}; quotes stay dark until executed.
          </p>
        </div>
        <Badge tone="lavender">Config-gated</Badge>
      </div>

      <div className="grid gap-2 sm:grid-cols-[auto_1fr_1fr_auto] sm:items-end">
        <div>
          <span className="mb-1 block text-[11px] font-medium text-text2">Side</span>
          <div role="group" aria-label="RFQ side" className="flex gap-1">
            {(['buy', 'sell'] as OrderSide[]).map((option) => (
              <Button
                key={option}
                size="sm"
                variant={side === option ? 'primary' : 'secondary'}
                aria-pressed={side === option}
                onClick={() => setSide(option)}
              >
                {option === 'buy' ? 'Buy' : 'Sell'}
              </Button>
            ))}
          </div>
        </div>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">RFQ quantity</span>
          <input
            aria-label="RFQ quantity"
            inputMode="numeric"
            value={qty}
            onChange={(event) => setQty(event.target.value)}
            className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">RFQ limit price</span>
          <input
            aria-label="RFQ limit price"
            inputMode="decimal"
            placeholder="0.00"
            value={price}
            onChange={(event) => setPrice(event.target.value)}
            className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
          />
        </label>
        <Button
          size="sm"
          onClick={submitRequest}
          loading={createRequest.isPending}
          disabled={price.trim().length === 0}
        >
          Post RFQ
        </Button>
      </div>
      {formError && (
        <p role="alert" className="mt-2 text-[11px] text-loss">
          {formError}
        </p>
      )}
      {mutationError != null && (
        <p role="alert" className="mt-2 text-[11px] text-loss">
          {formatApiError(mutationError)}
        </p>
      )}

      {viewQuery.isError && (
        <p role="alert" className="mt-2 text-[11px] text-loss">
          {formatApiError(viewQuery.error)}
        </p>
      )}

      <div className="mt-4 space-y-2">
        <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">Requests</h3>
        {requests.length === 0 ? (
          <p className="text-[11px] text-text3">No open RFQ requests yet.</p>
        ) : (
          <ul className="space-y-1.5">
            {requests.map((request) => (
              <li
                key={request.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-control border border-line/70 bg-canvas/40 px-2.5 py-2 text-[11px]"
              >
                <span className="text-text2">
                  <span className="font-semibold text-text">{request.side === 'buy' ? 'Buy' : 'Sell'}</span>{' '}
                  {request.qty} @ {formatUsd(request.price_cents)} · {request.requester_label}
                  {request.mine ? ' (you)' : ''} · {request.status}
                </span>
                <span className="flex items-center gap-1.5">
                  {request.mine && request.status === 'open' && (
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => cancelRequest.mutate(request.id)}
                      loading={cancelRequest.isPending}
                      aria-label={`Cancel RFQ request ${request.id}`}
                    >
                      Cancel request
                    </Button>
                  )}
                  {!request.mine && request.status === 'open' && (
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => {
                        setActiveRequestId(request.id)
                        setQuoteQty(String(request.qty))
                        setQuotePrice('')
                      }}
                      aria-label={`Quote RFQ request ${request.id}`}
                    >
                      Quote
                    </Button>
                  )}
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>

      {activeRequest && (
        <div className="mt-3 rounded-control border border-purple/30 bg-purple/[0.06] p-2.5">
          <p className="text-[11px] text-text2">
            Quote {activeRequest.id} ({activeRequest.qty} units)
          </p>
          <div className="mt-2 grid gap-2 sm:grid-cols-3">
            <input
              aria-label="RFQ quote price"
              inputMode="decimal"
              placeholder="Quote price"
              value={quotePrice}
              onChange={(event) => setQuotePrice(event.target.value)}
              className="num h-9 rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
            />
            <input
              aria-label="RFQ quote quantity"
              inputMode="numeric"
              value={quoteQty}
              onChange={(event) => setQuoteQty(event.target.value)}
              className="num h-9 rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
            />
            <Button
              size="sm"
              onClick={submitProviderQuote}
              loading={submitQuote.isPending}
              disabled={quotePrice.trim().length === 0}
            >
              Submit quote
            </Button>
          </div>
        </div>
      )}

      {quotes.length > 0 && (
        <div className="mt-4 space-y-2">
          <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">
            Visible quotes
          </h3>
          <ul className="space-y-1.5">
            {quotes.map((quote) => (
              <li
                key={quote.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-control border border-line/70 bg-canvas/40 px-2.5 py-2 text-[11px]"
              >
                <span className="text-text2">
                  <span className="font-semibold text-text">
                    {quote.side === 'buy' ? 'Bid' : 'Offer'} {formatUsd(quote.price_cents)}
                  </span>{' '}
                  × {quote.qty} from {quote.provider_label} · {quote.status}
                </span>
                <span className="flex items-center gap-1.5">
                  {quote.status === 'open' && quote.mine && (
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() => cancelQuote.mutate(quote.id)}
                      loading={cancelQuote.isPending}
                      aria-label={`Cancel RFQ quote ${quote.id}`}
                    >
                      Cancel quote
                    </Button>
                  )}
                  {quote.status === 'open' && requestMine.has(quote.request_id) && (
                    <Button
                      size="sm"
                      onClick={() => acceptQuote.mutate(quote.id)}
                      loading={acceptQuote.isPending}
                      aria-label={`Accept RFQ quote ${quote.id}`}
                    >
                      Accept quote
                    </Button>
                  )}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}

      {trades.length > 0 && (
        <div className="mt-4 space-y-2">
          <h3 className="text-micro font-semibold tracking-wide text-text3 uppercase">Receipts</h3>
          <ul className="space-y-1.5">
            {trades.map((trade) => (
              <li
                key={trade.id}
                className="rounded-control border border-line/70 bg-canvas/40 px-2.5 py-2 text-[11px] text-text2"
              >
                {trade.qty} × {formatUsd(trade.price_cents)} · buyer {trade.buyer_label} · seller{' '}
                {trade.seller_label} · fees {formatUsd(trade.buyer_fee_cents + trade.seller_fee_cents)}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  )
}
