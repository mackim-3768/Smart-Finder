import { CheckCircle2, History, RotateCcw, ShieldCheck } from 'lucide-react'
import { formatDateTime } from '../api'
import type { BatchRecord } from '../types'

interface Props {
  batches: BatchRecord[]
  busy: boolean
  onRollback: (batchId: string) => void
}

export function HistoryView({ batches, busy, onRollback }: Props) {
  if (batches.length === 0) {
    return (
      <div className="rounded-2xl border border-dashed border-slate-800 bg-slate-900/40 p-12 text-center text-xs text-slate-500">
        <History className="w-8 h-8 mx-auto mb-2 text-slate-600" />
        아직 실행된 정리 작업 이력이 없습니다.
      </div>
    )
  }

  return (
    <div className="space-y-4">
      {batches.map((b) => (
        <div
          key={b.batch_id}
          className="rounded-2xl border border-slate-800 bg-slate-900/70 p-5 space-y-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="flex items-center gap-2">
                <span className="font-mono text-xs font-semibold text-white">{b.batch_id}</span>
                <span
                  className={`rounded-full px-2.5 py-0.5 text-[11px] font-medium ${
                    b.status === 'rolled_back'
                      ? 'bg-slate-800 text-slate-400'
                      : b.status === 'applied'
                        ? 'bg-emerald-500/15 text-emerald-300'
                        : 'bg-amber-500/15 text-amber-300'
                  }`}
                >
                  {b.status === 'rolled_back'
                    ? '원상복구 완료'
                    : b.status === 'applied'
                      ? '정리 완료'
                      : '부분 완료'}
                </span>
              </div>
              <div className="text-[11px] text-slate-400 mt-1">
                {formatDateTime(b.created_at)} · 이동 {b.moved_count}건
                {b.failed_count > 0 ? ` · 실패 ${b.failed_count}건` : ''}
                {b.rolled_back_at ? ` · 복구됨 ${formatDateTime(b.rolled_back_at)}` : ''}
              </div>
            </div>

            <button
              disabled={busy || b.status === 'rolled_back'}
              onClick={() => onRollback(b.batch_id)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800 px-3.5 py-2 text-xs font-semibold text-slate-200 hover:bg-indigo-600 hover:border-indigo-500 disabled:opacity-40 transition"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              {b.status === 'rolled_back' ? '복구 완료됨' : '이 배치 전체 원상복구'}
            </button>
          </div>

          <div className="divide-y divide-slate-800/70 rounded-xl border border-slate-800 bg-slate-950/60 overflow-hidden max-h-60 overflow-y-auto">
            {b.operations.map((op) => (
              <div key={op.op_id} className="px-3.5 py-2.5 text-[11px] flex items-center justify-between gap-2">
                <div className="min-w-0 font-mono space-y-0.5">
                  <div className="text-slate-400 truncate">From: {op.source_path}</div>
                  <div className="text-indigo-300 truncate">To: {op.target_path}</div>
                  {op.error && <div className="text-rose-400">{op.error}</div>}
                </div>
                <div className="shrink-0 flex items-center gap-1.5">
                  {op.verified && (
                    <span className="inline-flex items-center gap-1 rounded bg-emerald-500/10 px-2 py-0.5 text-[10px] text-emerald-300">
                      <ShieldCheck className="w-3 h-3" /> SHA-256 일치
                    </span>
                  )}
                  <span className="inline-flex items-center gap-1 text-slate-400">
                    <CheckCircle2 className="w-3 h-3" /> {op.status}
                  </span>
                </div>
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  )
}
