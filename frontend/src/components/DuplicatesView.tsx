import { Copy, GitBranch, ShieldAlert } from 'lucide-react'
import { formatBytes, formatDateTime } from '../api'
import type { OrganizationPlan } from '../types'

interface Props {
  plan: OrganizationPlan | null
}

export function DuplicatesView({ plan }: Props) {
  if (!plan) {
    return (
      <div className="rounded-2xl border border-dashed border-slate-800 bg-slate-900/40 p-12 text-center text-sm text-slate-400">
        먼저 정리 미리보기 분석을 실행하면 중복 파일과 문서 버전 계보가 여기에 표시됩니다.
      </div>
    )
  }

  const badgeForVersion = (status: string) => {
    switch (status) {
      case 'latest_candidate':
        return 'bg-emerald-500/20 text-emerald-300 border-emerald-500/40'
      case 'exact_duplicate':
        return 'bg-amber-500/20 text-amber-300 border-amber-500/40'
      case 'initial':
        return 'bg-slate-800 text-slate-300 border-slate-700'
      default:
        return 'bg-indigo-500/15 text-indigo-300 border-indigo-500/30'
    }
  }

  const labelForVersion = (status: string) => {
    switch (status) {
      case 'latest_candidate':
        return '최신 후보'
      case 'exact_duplicate':
        return '완전 중복'
      case 'initial':
        return '최초 버전'
      default:
        return '수정본'
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex items-center gap-2.5 rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-3 text-xs text-amber-200">
        <ShieldAlert className="w-4 h-4 shrink-0" />
        <span>
          안전 원칙: 유사도가 높아도 <strong>자동 삭제는 금지</strong>되며, 최신 버전은 후보로만
          제시되고 이전 버전은 <code className="font-mono">History</code>, 동일 파일은{' '}
          <code className="font-mono">99. Review/Duplicates</code>로 안전하게 분리됩니다.
        </span>
      </div>

      {/* 문서 버전 계보 섹션 (기획서 8장) */}
      <section className="space-y-3">
        <h3 className="text-sm font-semibold text-white flex items-center gap-2">
          <GitBranch className="w-4 h-4 text-indigo-400" />
          문서 버전 계보 ({plan.version_groups.length}개 그룹)
        </h3>

        {plan.version_groups.length === 0 ? (
          <div className="rounded-xl border border-slate-800 bg-slate-900/50 p-6 text-xs text-slate-500">
            탐지된 파생/버전 문서 그룹이 없습니다.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4">
            {plan.version_groups.map((vg) => (
              <div
                key={vg.group_id}
                className="rounded-2xl border border-slate-800 bg-slate-900/70 p-5 space-y-4"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h4 className="text-base font-semibold text-white">{vg.base_title}</h4>
                    <p className="text-xs text-slate-400 mt-0.5">
                      추천 프로젝트 폴더: <span className="text-indigo-300">{vg.project_folder}</span>{' '}
                      · 총 {vg.members.length}개 파일
                    </p>
                  </div>
                  <div className="flex flex-wrap gap-2 text-[11px]">
                    <span className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-emerald-300">
                      Current / 최신 후보 {vg.recommended_split.Current ?? 1}개
                    </span>
                    <span className="rounded-lg border border-indigo-500/30 bg-indigo-500/10 px-2.5 py-1 text-indigo-300">
                      History / 이전 버전 {vg.recommended_split.History ?? 0}개
                    </span>
                    <span className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1 text-amber-300">
                      Duplicates / 동일 파일 {vg.recommended_split.Duplicates ?? 0}개
                    </span>
                  </div>
                </div>

                <div className="divide-y divide-slate-800/80 rounded-xl border border-slate-800 bg-slate-950/60 overflow-hidden">
                  {vg.members.map((m) => (
                    <div
                      key={m.file_id}
                      className="flex flex-wrap items-center justify-between gap-2 px-4 py-3 text-xs"
                    >
                      <div className="min-w-0">
                        <div className="font-medium text-slate-100 truncate">{m.filename}</div>
                        <div className="text-[11px] text-slate-500 flex flex-wrap gap-3 mt-0.5">
                          <span>{formatDateTime(m.modified_at)}</span>
                          <span>{formatBytes(m.size_bytes)}</span>
                          <span>SHA: {m.sha256.slice(0, 8)}</span>
                          {m.slide_diff_summary && (
                            <span className="text-sky-300">{m.slide_diff_summary}</span>
                          )}
                        </div>
                      </div>
                      <span
                        className={`rounded-full border px-2.5 py-0.5 text-[11px] font-medium ${badgeForVersion(
                          m.status,
                        )}`}
                      >
                        {labelForVersion(m.status)}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* 완전 중복 / 내용 동일 / 유사 이미지 섹션 */}
      <section className="space-y-3">
        <h3 className="text-sm font-semibold text-white flex items-center gap-2">
          <Copy className="w-4 h-4 text-amber-400" />
          중복 파일 탐지 ({plan.duplicate_groups.length}개 그룹)
        </h3>

        {plan.duplicate_groups.length === 0 ? (
          <div className="rounded-xl border border-slate-800 bg-slate-900/50 p-6 text-xs text-slate-500">
            탐지된 중복 파일이 없습니다.
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-3">
            {plan.duplicate_groups.map((dg) => (
              <div
                key={dg.group_id}
                className="rounded-2xl border border-slate-800 bg-slate-900/70 p-4 space-y-3"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <span className="text-sm font-semibold text-white">{dg.label}</span>
                    <p className="text-[11px] text-slate-400 mt-0.5">{dg.recommended_action}</p>
                  </div>
                  <span className="rounded-lg bg-slate-800 px-2.5 py-1 text-[11px] text-slate-300">
                    분리 가능 용량: {formatBytes(dg.reclaimable_bytes)}
                  </span>
                </div>
                <div className="space-y-1.5">
                  {dg.members.map((m) => (
                    <div
                      key={m.file_id}
                      className="flex items-center justify-between rounded-lg border border-slate-800/80 bg-slate-950/60 px-3 py-2 text-xs"
                    >
                      <div className="min-w-0">
                        <div className="text-slate-200 font-medium truncate">{m.filename}</div>
                        <div className="text-[11px] text-slate-500 truncate font-mono">{m.path}</div>
                      </div>
                      <span
                        className={`shrink-0 ml-2 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                          m.role === 'primary'
                            ? 'bg-emerald-500/15 text-emerald-300'
                            : 'bg-amber-500/15 text-amber-300'
                        }`}
                      >
                        {m.role === 'primary' ? '원본 유지' : `중복 (${m.similarity}%)`}
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  )
}
