import { useState } from 'react'
import { FileSearch, Search, Tag } from 'lucide-react'
import { api, formatBytes, formatDateTime } from '../api'
import type { SearchResult } from '../types'

interface Props {
  profile: string
}

const EXAMPLE_QUERIES = [
  '삼성 보안팀에 제출했던 AWS 점검 자료 찾아줘',
  'ASA AWS 이관 관련 회의록',
  '와이온랩 학교폭력 예방 AI 제안서',
  '스마트워치 BLE 심박 센서 기술검토',
  'Exynos AI Portal 최신 개선안',
]

export function SearchView({ profile }: Props) {
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<SearchResult[]>([])
  const [searched, setSearched] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const runSearch = async (q: string) => {
    const trimmed = q.trim()
    if (!trimmed) return
    setQuery(trimmed)
    setLoading(true)
    setError(null)
    try {
      const res = await api.search(profile, trimmed, 15)
      setResults(res.results)
      setSearched(true)
    } catch (e) {
      setError(e instanceof Error ? e.message : '검색 실패')
    } finally {
      setLoading(false)
    }
  }

  return (
    <div className="space-y-5">
      <div className="rounded-2xl border border-slate-800 bg-slate-900/70 p-5">
        <h3 className="text-sm font-semibold text-white mb-1">자연어 시맨틱 파일 검색</h3>
        <p className="text-xs text-slate-400 mb-3">
          파일 이름이 기억나지 않아도 내용과 프로젝트 맥락으로 로컬 인덱스를 즉시 검색합니다.
        </p>

        <form
          onSubmit={(e) => {
            e.preventDefault()
            runSearch(query)
          }}
          className="flex gap-2"
        >
          <div className="relative flex-1">
            <Search className="w-4 h-4 text-slate-400 absolute left-3.5 top-1/2 -translate-y-1/2" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="예: 삼성 보안팀에 제출했던 AWS 점검 자료 찾아줘"
              className="w-full rounded-xl border border-slate-700 bg-slate-950 pl-10 pr-4 py-2.5 text-sm text-white placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
            />
          </div>
          <button
            type="submit"
            disabled={loading || !query.trim()}
            className="rounded-xl bg-indigo-600 px-5 py-2.5 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
          >
            {loading ? '검색 중...' : '검색'}
          </button>
        </form>

        <div className="mt-3 flex flex-wrap gap-1.5">
          {EXAMPLE_QUERIES.map((ex) => (
            <button
              key={ex}
              onClick={() => runSearch(ex)}
              className="rounded-full border border-slate-700/80 bg-slate-800/60 px-3 py-1 text-[11px] text-slate-300 hover:border-indigo-500/50 hover:text-indigo-200 transition"
            >
              {ex}
            </button>
          ))}
        </div>
      </div>

      {error && (
        <div className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-4 py-3 text-xs text-rose-300">
          {error}
        </div>
      )}

      {searched && results.length === 0 && !loading && (
        <div className="rounded-2xl border border-slate-800 bg-slate-900/40 p-10 text-center text-xs text-slate-500">
          <FileSearch className="w-8 h-8 mx-auto mb-2 text-slate-600" />
          일치하는 인덱싱된 파일이 없습니다. 먼저 폴더를 분석해 로컬 인덱스를 생성해 주세요.
        </div>
      )}

      <div className="space-y-3">
        {results.map((r) => (
          <div
            key={r.file_id}
            className="rounded-2xl border border-slate-800 bg-slate-900/70 p-4 hover:border-indigo-500/40 transition"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0">
                <div className="text-sm font-semibold text-white truncate">{r.filename}</div>
                <div className="text-xs text-indigo-300 mt-0.5">{r.folder_label}</div>
              </div>
              <span className="shrink-0 rounded-full border border-indigo-400/40 bg-indigo-500/15 px-3 py-0.5 text-xs font-semibold text-indigo-200">
                {Math.round(r.score)}점
              </span>
            </div>
            <p className="text-xs text-slate-300/90 mt-2.5 leading-relaxed bg-slate-950/60 rounded-lg px-3 py-2 border border-slate-800/70">
              {r.snippet}
            </p>
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-500">
              <div className="flex flex-wrap gap-1">
                {r.keywords.slice(0, 6).map((kw) => (
                  <span
                    key={kw}
                    className="inline-flex items-center gap-1 rounded bg-slate-800 px-2 py-0.5 text-[10px] text-slate-300"
                  >
                    <Tag className="w-2.5 h-2.5 text-indigo-400" /> {kw}
                  </span>
                ))}
              </div>
              <span className="font-mono">
                {formatBytes(r.size_bytes)} · {formatDateTime(r.modified_at)}
              </span>
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}
